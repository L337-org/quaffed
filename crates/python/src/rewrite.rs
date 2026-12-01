// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Gavin Lucas

//! A rewrite template in Python - the `with` side of a structural `replace` - checked against
//! the pattern whose captures it writes back.
//!
//! Each `$` before a name is claimed and replaced by a placeholder, as on the match side, and the
//! result is parsed, so that Ruff decides where each one landed.  In code it is a hole: the
//! captured code is written there.  In a string, an f-string's or t-string's literal part, or a
//! comment, it interpolates: the captured source text is written there verbatim.  `${name}` is
//! the same as `$name` anywhere, and separates a name from the text after it, which a name
//! otherwise runs into as an identifier does.  Anything else after a `$` that is a name or a brace
//! is an error rather than literal text, so a typo, a name run into the text after it, or a
//! value filter stops the run instead of reaching a file as literal text.  A `$` before
//! anything else is ordinary text, and a literal `$` before a name is written in Python's own
//! spelling, `\x24` or implicit concatenation.

use std::fmt;

use quaffed_syntax::{Arena, Hole, NodeId, ParseError, Pattern, Rewrite, Site, hole_name_len};
use ruff_python_ast::token::TokenKind;
use ruff_python_parser::{Mode, ParseOptions};
use ruff_text_size::Ranged;

use crate::pattern::{
    Claim, DECORATED, Substituted, alike_separators, node_spanning, non_ascii_name, not_ascii,
    parse_as, parse_either, placeholder_stem, starred_where_refused,
};

/// Why a rewrite template could not be compiled.  Each that has a place carries it as a byte
/// offset into the template as written, which [`RewriteError::offset`] gives; the message leaves
/// it out, for the caller to place in terms its reader knows.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RewriteError {
    /// The template, with its holes, is not Python.
    Invalid {
        /// What the parser said, verbatim.
        message: String,
        /// Where in the template the error starts.
        offset: usize,
    },
    /// A `$` before a name the pattern does not bind: a typo, a name run into the text after it
    /// (`$name_id` for `name` then `_id`), or a literal `$` before a name.
    Unbound {
        /// What was written, `$name` or `${name}`.
        spelled: String,
        /// Where.
        offset: usize,
    },
    /// `${` followed by anything but a name and `}`, such as a value filter, `${name|upper}`.
    NotAName {
        /// What was written, from `$` to the closing brace if there is one on the line.
        spelled: String,
        /// Where.
        offset: usize,
    },
    /// `$_`, `$...` or `$_...` in a rewrite, which binds nothing, so there is nothing to write.
    BindsNothing {
        /// What was written.
        spelled: String,
        /// Where.
        offset: usize,
    },
    /// A name the pattern binds to one node written as a sequence, or the other way round.
    MixedHole {
        /// The name.
        name: String,
        /// Where.
        offset: usize,
        /// Whether the rewrite writes it as a sequence, `$name...`.
        sequence: bool,
    },
    /// A hole inside a name Python reads as one, `x$a` or `import a.$m`, so it is no node of its
    /// own.
    InsideAName {
        /// What was written.
        spelled: String,
        /// Where.
        offset: usize,
    },
    /// A `$` before a name with a letter outside ASCII in it, `$é` or `$aé`, wherever it stands:
    /// a hole's name is ASCII whatever the language, and such a `$` is no more text than one
    /// before an ASCII name is.
    NonAsciiName {
        /// What was written, from `$` to the end of the identifier Python would read.
        spelled: String,
        /// Where.
        offset: usize,
    },
    /// `$~name`, `$~name...` or `$~...` in a rewrite, wherever it stands.  A `~` says, where the
    /// pattern binds a name, that it may be empty; a rewrite writes the name as `$name`, which
    /// writes nothing where it captured nothing.
    MayBeEmpty {
        /// What was written.
        spelled: String,
        /// The same written without `~`.
        plain: String,
        /// Where.
        offset: usize,
    },
    /// A name the pattern binds only with `~`, which may capture nothing, written where the code
    /// cannot do without it, such as `x = $v` or `h(k=$v)`.
    CannotBeLeftOut {
        /// What was written.
        spelled: String,
        /// Where.
        offset: usize,
    },
    /// The template is longer than an arena's offsets reach.
    TooLong(quaffed_syntax::TooLong),
}

impl RewriteError {
    /// Where in the template as written the error is, as a byte offset, if it has a place.
    #[must_use]
    pub fn offset(&self) -> Option<usize> {
        match self {
            RewriteError::Invalid { offset, .. }
            | RewriteError::Unbound { offset, .. }
            | RewriteError::NotAName { offset, .. }
            | RewriteError::BindsNothing { offset, .. }
            | RewriteError::MixedHole { offset, .. }
            | RewriteError::InsideAName { offset, .. }
            | RewriteError::NonAsciiName { offset, .. }
            | RewriteError::MayBeEmpty { offset, .. }
            | RewriteError::CannotBeLeftOut { offset, .. } => Some(*offset),
            RewriteError::TooLong(_) => None,
        }
    }
}

impl fmt::Display for RewriteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RewriteError::Invalid { message, .. } => {
                write!(f, "the rewrite is not Python: {message}")
            }
            RewriteError::Unbound { spelled, .. } => write!(
                f,
                "\"{spelled}\" names nothing the pattern binds: check the spelling, put braces \
                 round a name followed by more text, as in \"${{name}}_id\", or write a literal \
                 dollar as Python does, \"\\x24\" or '$' 'text'"
            ),
            RewriteError::NotAName { spelled, .. } => write!(
                f,
                "\"{spelled}\" is not a name the pattern binds: inside braces only a bound name \
                 may stand, as in \"${{name}}\"; for a literal dollar, write it as Python does, \
                 \"\\x24\", as in f\"\\x24{{$amount}}\""
            ),
            RewriteError::BindsNothing { spelled, .. } => write!(
                f,
                "\"{spelled}\" binds nothing, so a rewrite has nothing to write for it: name the \
                 hole in the pattern and use that name here"
            ),
            RewriteError::MixedHole { name, sequence, .. } => {
                let (pattern, here) = if *sequence {
                    ("one node", format!("\"${name}...\""))
                } else {
                    ("a sequence", format!("\"${name}\""))
                };
                write!(
                    f,
                    "the pattern binds \"${name}\" to {pattern}, but the rewrite writes {here}: \
                     write it as the pattern does"
                )
            }
            RewriteError::InsideAName { spelled, .. } => write!(
                f,
                "\"{spelled}\" stands inside a name Python reads as one, so it cannot be written \
                 back there: a hole can stand for a whole name, but not for part of one"
            ),
            RewriteError::NonAsciiName { spelled, .. } => not_ascii(f, spelled),
            RewriteError::MayBeEmpty { spelled, plain, .. } => write!(
                f,
                "\"{spelled}\" is written \"{plain}\" in a rewrite: the \"~\" says where the \
                 pattern binds a name that it may be empty, and the rewrite writes nothing for a \
                 name that captured nothing"
            ),
            RewriteError::CannotBeLeftOut { spelled, .. } => write!(
                f,
                "\"{spelled}\" may write nothing, since the pattern binds it with \"~\", but the code \
                 cannot leave out what stands here without changing what is around it: write it \
                 where the code can do without it, such as among a call's arguments, or bind it \
                 without \"~\""
            ),
            RewriteError::TooLong(err) => err.fmt(f),
        }
    }
}

impl std::error::Error for RewriteError {}

/// What follows a claimed `$`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spelling {
    /// `$name` or `$name...`.
    Bare,
    /// `${name}`.
    Braced,
    /// `$...`, which in a literal is ordinary text.
    Dots,
}

/// `text`, a structural `replace`'s rewrite template in Python, compiled against `pattern`, the
/// pattern whose captures it writes back.
///
/// # Errors
///
/// Returns a [`RewriteError`] if the template is not Python, names something the pattern does
/// not bind, writes `${` before anything but a bound name and `}`, uses `$_` or `$...`, writes a
/// name as a sequence that the pattern binds to one node or the other way round,
/// puts a hole inside a name, or is too long.  A template with no code - empty, or only
/// whitespace and comments - compiles, and [`Rewrite::has_code`] says so.  Nothing partial
/// is returned.
///
/// # Panics
///
/// If text that parsed into an arena does not parse again for its tokens, which would be a
/// defect in Ruff, not an input.
pub fn compile_rewrite(text: &str, pattern: &Pattern) -> Result<Rewrite, RewriteError> {
    let bound = |name: &str| -> Option<bool> {
        pattern
            .holes()
            .find(|(_, hole)| hole.name.as_deref() == Some(name))
            .map(|(_, hole)| hole.sequence)
    };
    let (claims, spellings) = claim(text)?;
    let stem = placeholder_stem(text);
    // A template of decorators alone, as a pattern can be, is parsed with a definition after it
    // to decorate; only its sites are read from the parse, and they lie before it.  A hole where
    // Python allows no plain name is starred, as in a pattern.
    let parse = |text: &str| match parse_either(text) {
        Ok((mode, arena)) => Ok((mode, arena.into_owned(), false)),
        Err(err) if text.trim_start().starts_with('@') => {
            parse_as(&format!("{text}{DECORATED}"), Mode::Module)
                .map(|arena| (Mode::Module, arena.into_owned(), true))
                .map_err(|_| err)
        }
        Err(err) => Err(err),
    };
    let spans = |(_, arena, _): &(Mode, Arena<'static>, bool), range: &std::ops::Range<usize>| {
        node_spanning(arena, range).is_some()
    };
    let (starred, substituted, (mode, arena, decorated)) = starred_where_refused(
        text, &claims, &stem, parse, spans,
    )
    .map_err(|(err, substituted)| match err {
        ParseError::Invalid { message, offset } => RewriteError::Invalid {
            message,
            offset: substituted.written_offset(offset),
        },
        ParseError::TooLong(err) => RewriteError::TooLong(err),
    })?;
    let with_definition = format!("{}{DECORATED}", substituted.text);
    let parsed_text = if decorated {
        with_definition.as_str()
    } else {
        substituted.text.as_str()
    };
    let has_code = arena.children(arena.root()).next().is_some();
    let parsed = ruff_python_parser::parse(parsed_text, ParseOptions::from(mode))
        .expect("text the arena was built from parses again");
    let lists = crate::lists::lists(parsed_text, mode).map_err(|err| invalid(err, &substituted))?;
    let mut sites = Vec::new();
    for (i, ((claim, spelling), placed)) in claims
        .iter()
        .zip(&spellings)
        .zip(&substituted.placeholders)
        .enumerate()
    {
        // A starred placeholder's range takes in its star, and its name follows it.
        let star = starred
            .iter()
            .find(|(at, _)| *at == i)
            .map_or(0, |(_, star)| star.len());
        let name = placed.start + star..placed.end;
        let token = parsed
            .tokens()
            .iter()
            .find(|token| {
                let range = token.range();
                usize::from(range.start()) <= name.start && name.end <= usize::from(range.end())
            })
            .map(|token| (token.kind(), token.range()));
        let site = match token {
            Some((
                TokenKind::String
                | TokenKind::FStringMiddle
                | TokenKind::TStringMiddle
                | TokenKind::Comment,
                _,
            )) => literal_site(text, claim, *spelling, &bound)?,
            Some((TokenKind::Identifier, range))
                if usize::from(range.start()) == name.start
                    && usize::from(range.end()) == name.end
                    && node_spanning(&arena, placed).is_some() =>
            {
                let site = code_site(text, claim, *spelling, &bound)?;
                let cutting = Cutting {
                    lists: &lists,
                    arena: &arena,
                    parsed: parsed_text,
                    mode,
                    substituted: &substituted,
                };
                let node = node_spanning(&arena, placed).expect("checked above");
                cutting.cut(
                    site,
                    node,
                    claim,
                    text,
                    may_be_empty(pattern, name_of(claim)),
                )?
            }
            _ => {
                return Err(RewriteError::InsideAName {
                    spelled: text[claim.written.clone()].to_owned(),
                    offset: claim.written.start,
                });
            }
        };
        sites.extend(site);
    }
    Ok(Rewrite::new(text.to_owned(), sites, has_code))
}

/// Whether `name` may capture nothing: every hole of `pattern` that binds it may be empty.
fn may_be_empty(pattern: &Pattern, name: &str) -> bool {
    let mut holes = pattern
        .holes()
        .filter(|(_, hole)| hole.name.as_deref() == Some(name))
        .peekable();
    holes.peek().is_some() && holes.all(|(_, hole)| hole.may_be_empty)
}

/// A parse error in `substituted`, the template with placeholders, as the template's own.
fn invalid(err: ParseError, substituted: &Substituted) -> RewriteError {
    match err {
        ParseError::Invalid { message, offset } => RewriteError::Invalid {
            message,
            offset: substituted.written_offset(offset),
        },
        ParseError::TooLong(err) => RewriteError::TooLong(err),
    }
}

/// The name a claim spells, or nothing for one that binds none.
fn name_of(claim: &Claim) -> &str {
    claim.hole.name.as_deref().unwrap_or("")
}

/// What [`Cutting::site`] gives: [`Site::when_empty`], [`Site::before`], [`Site::after`] and
/// [`Site::around`].
type Cut = (
    std::ops::Range<usize>,
    Option<usize>,
    Option<usize>,
    Option<std::ops::Range<usize>>,
);

/// A template's text as parsed, with what deciding what a code site takes with it reads.
struct Cutting<'a> {
    lists: &'a [Vec<std::ops::Range<usize>>],
    arena: &'a Arena<'a>,
    parsed: &'a str,
    mode: Mode,
    substituted: &'a Substituted,
}

impl Cutting<'_> {
    /// `site`, the code site `node` written at `claim` in `text`, with what it takes with it
    /// where its name captured nothing ([`Cutting::site`]); or, where the code cannot do without
    /// it and its name `may_be_empty`, why it is refused.
    fn cut(
        &self,
        mut site: Site,
        node: NodeId,
        claim: &Claim,
        text: &str,
        may_be_empty: bool,
    ) -> Result<Option<Site>, RewriteError> {
        match self.site(node, claim) {
            Some(cut) => (site.when_empty, site.before, site.after, site.around) = cut,
            None if may_be_empty => {
                return Err(RewriteError::CannotBeLeftOut {
                    spelled: text[claim.written.clone()].to_owned(),
                    offset: claim.written.start,
                });
            }
            None => {}
        }
        Ok(Some(site))
    }

    /// The tree of the template with `cut` taken out, as its kinds in pre-order, if it parses.
    fn shape(&self, cut: &std::ops::Range<usize>) -> Option<Vec<&'static str>> {
        let text = format!("{}{}", &self.parsed[..cut.start], &self.parsed[cut.end..]);
        let arena = parse_as(&text, self.mode).ok()?;
        Some(arena.nodes().map(|n| arena.kind(n).name()).collect())
    }

    /// The template's tree less `gone` and what it holds, as its kinds in pre-order.
    fn without(&self, gone: NodeId) -> Vec<&'static str> {
        let outer = self.arena.range(gone);
        self.arena
            .nodes()
            .filter(|&node| {
                let range = self.arena.range(node);
                !(node >= gone && outer.start <= range.start && range.end <= outer.end)
            })
            .map(|node| self.arena.kind(node).name())
            .collect()
    }

    fn written(&self, range: &std::ops::Range<usize>) -> std::ops::Range<usize> {
        self.substituted.written_offset(range.start)..self.substituted.written_offset(range.end)
    }

    /// What the code site `node`, written at `claim`, takes with it where its name captured
    /// nothing, in the template as written, asking Python's parser: the template less what it
    /// takes must be its tree less the site, or less the node around it that held only it, which
    /// the code then leaves out, as Python does a class's empty brackets.  Where the site is an
    /// item of a list whose separators on either side are alike, where those separators start and
    /// end, so that items side by side go together; elsewhere, the site with the layout before
    /// it, and a comma before that where the code is the same without it, as after a `/`.  Where
    /// every item of a node is such a site and the node goes when they all do, that node.  `None`
    /// where the code cannot do without it.
    fn site(&self, node: NodeId, claim: &Claim) -> Option<Cut> {
        let range = self.arena.range(node);
        let parent = self
            .arena
            .nodes()
            .find(|&n| self.arena.children(n).any(|c| c == node));
        let fits = |cut: &std::ops::Range<usize>| {
            self.shape(cut).is_some_and(|shape| {
                shape == self.without(node) || parent.is_some_and(|up| shape == self.without(up))
            })
        };
        // A node that holds only sites and goes when they all do.
        let around = parent.and_then(|up| {
            let children: Vec<NodeId> = self.arena.children(up).collect();
            let whole = self.arena.range(up);
            let span = self.arena.range(children[0]).start
                ..self.arena.range(children[children.len() - 1]).end;
            (whole != span
                && self.shape(&whole).is_some()
                && self.shape(&whole) == self.shape(&span))
            .then(|| self.written(&whole))
        });
        let place = self.lists.iter().find_map(|list| {
            list.iter()
                .position(|item| *item == range)
                .map(|at| (list, at))
        });
        if let Some((list, at)) =
            place.filter(|&(list, at)| list.len() > 1 && alike_separators(self.parsed, list, at))
        {
            let before = at.checked_sub(1).map(|before| list[before].end);
            let after = list.get(at + 1).map(|after| after.start);
            let cut =
                before.map_or_else(|| range.start..after.unwrap_or(range.end), |b| b..range.end);
            return fits(&cut).then(|| {
                (
                    claim.written.clone(),
                    before.map(|b| self.substituted.written_offset(b)),
                    after.map(|a| self.substituted.written_offset(a)),
                    around,
                )
            });
        }
        // Alone: with the layout before it, and a comma before that, where the code allows.
        let text = self.parsed;
        let spaced = text[..range.start].trim_end_matches([' ', '\t']).len();
        let comma = text[..spaced]
            .strip_suffix(',')
            .map(|before| before.trim_end_matches([' ', '\t']).len());
        let alone = [comma, Some(spaced), Some(range.start)]
            .into_iter()
            .flatten()
            .map(|start| start..range.end)
            .find(|cut| fits(cut))?;
        let when_empty = match parent {
            Some(up) if self.shape(&alone) == Some(self.without(up)) && around.is_some() => {
                around.clone().expect("checked")
            }
            _ => self.written(&alone),
        };
        Some((when_empty, None, None, around))
    }
}

/// The site a claim inside a string, an f-string's or t-string's literal part, or a comment
/// is, if it is one: `$...` there is ordinary text, and the dots after `$name` are text after
/// the name.
fn literal_site(
    text: &str,
    claim: &Claim,
    spelling: Spelling,
    bound: &impl Fn(&str) -> Option<bool>,
) -> Result<Option<Site>, RewriteError> {
    let offset = claim.written.start;
    let (name, written) = match spelling {
        Spelling::Dots => return Ok(None),
        Spelling::Braced => (
            &text[offset + 2..claim.written.end - 1],
            claim.written.clone(),
        ),
        Spelling::Bare => {
            let name = claim.hole.name.as_deref().unwrap_or("_");
            (name, offset..offset + 1 + name.len())
        }
    };
    if bound(name).is_none() {
        return Err(RewriteError::Unbound {
            spelled: text[written].to_owned(),
            offset,
        });
    }
    Ok(Some(Site {
        when_empty: written.clone(),
        before: None,
        after: None,
        around: None,
        written,
        name: name.to_owned(),
        in_literal: true,
    }))
}

/// The site a claim in code is: a hole the pattern binds, written as the pattern binds it.
fn code_site(
    text: &str,
    claim: &Claim,
    spelling: Spelling,
    bound: &impl Fn(&str) -> Option<bool>,
) -> Result<Site, RewriteError> {
    let spelled = &text[claim.written.clone()];
    let offset = claim.written.start;
    let Some(name) = claim.hole.name.as_deref() else {
        return Err(RewriteError::BindsNothing {
            spelled: spelled.to_owned(),
            offset,
        });
    };
    match bound(name) {
        None => Err(RewriteError::Unbound {
            spelled: if spelling == Spelling::Braced {
                format!("${{{name}}}")
            } else {
                format!("${name}")
            },
            offset,
        }),
        Some(sequence) if sequence != claim.hole.sequence => Err(RewriteError::MixedHole {
            name: name.to_owned(),
            offset,
            sequence: claim.hole.sequence,
        }),
        Some(_) => Ok(Site {
            written: claim.written.clone(),
            name: name.to_owned(),
            in_literal: false,
            when_empty: claim.written.clone(),
            before: None,
            after: None,
            around: None,
        }),
    }
}

/// Refuses what the `$` at `start` of `text` spells, if it is a name with a letter outside ASCII
/// in it, or a hole written with `~`: neither is ever text in a template.
fn refused_spelling(text: &str, start: usize) -> Result<(), RewriteError> {
    let after = start + 1;
    let foreign = non_ascii_name(&text[start..]);
    if foreign > 0 {
        return Err(RewriteError::NonAsciiName {
            spelled: text[start..start + foreign].to_owned(),
            offset: start,
        });
    }
    if let Some(rest) = text[after..].strip_prefix('~') {
        let length = if rest.starts_with("...") {
            3
        } else {
            let name = hole_name_len(rest);
            name + if name > 0 && rest[name..].starts_with("...") {
                3
            } else {
                0
            }
        };
        if length > 0 {
            let end = after + 1 + length;
            return Err(RewriteError::MayBeEmpty {
                spelled: text[start..end].to_owned(),
                plain: format!("${}", &text[after + 1..end]),
                offset: start,
            });
        }
    }
    Ok(())
}

/// Every `$` the template spells before a name, a brace or `...`, in order, with how it is
/// spelled; where it landed is learnt only from the parse.  `$_`, `$_...` and `${_}` are refused
/// here, wherever they stand, since `_` is never bound; so is `${` before anything but a name and
/// `}`, which is an error in a literal and not Python in code.
fn claim(text: &str) -> Result<(Vec<Claim>, Vec<Spelling>), RewriteError> {
    let mut claims = Vec::new();
    let mut spellings = Vec::new();
    let mut at = 0;
    while let Some(found) = text[at..].find('$') {
        let start = at + found;
        let after = start + 1;
        refused_spelling(text, start)?;
        if text[after..].starts_with('{') {
            let length = hole_name_len(&text[after + 1..]);
            let close = after + 1 + length;
            if length == 0 || !text[close..].starts_with('}') {
                let line_end = text[after..].find('\n').map_or(text.len(), |i| after + i);
                let end = text[after..line_end]
                    .find('}')
                    .map_or(after + 1, |i| after + i + 1);
                return Err(RewriteError::NotAName {
                    spelled: text[start..end].to_owned(),
                    offset: start,
                });
            }
            if &text[after + 1..close] == "_" {
                return Err(RewriteError::BindsNothing {
                    spelled: text[start..=close].to_owned(),
                    offset: start,
                });
            }
            claims.push(Claim {
                written: start..close + 1,
                hole: Hole {
                    name: Some(text[after + 1..close].to_owned()),
                    sequence: false,
                    may_be_empty: false,
                },
            });
            spellings.push(Spelling::Braced);
            at = close + 1;
            continue;
        }
        if text[after..].starts_with("...") {
            claims.push(Claim {
                written: start..after + 3,
                hole: Hole {
                    name: None,
                    sequence: true,
                    may_be_empty: false,
                },
            });
            spellings.push(Spelling::Dots);
            at = after + 3;
            continue;
        }
        let length = hole_name_len(&text[after..]);
        if length == 0 {
            // A bare `$`, or one before something that is neither a name nor a brace: text.
            at = after;
            continue;
        }
        let name = &text[after..after + length];
        let mut end = after + length;
        let sequence = text[end..].starts_with("...");
        if sequence {
            end += 3;
        }
        if name == "_" {
            return Err(RewriteError::BindsNothing {
                spelled: text[start..end].to_owned(),
                offset: start,
            });
        }
        claims.push(Claim {
            written: start..end,
            hole: Hole {
                name: Some(name.to_owned()),
                sequence,
                may_be_empty: false,
            },
        });
        spellings.push(Spelling::Bare);
        at = end;
    }
    Ok((claims, spellings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile_pattern;

    /// A pattern binding `name`, `v`, `a`, `scheme`, `host`, `path`, `mime` and `fn` to one node
    /// each, and `args` to a sequence.
    fn binder() -> Pattern {
        compile_pattern("f($name, $v, $a, $scheme, $host, $path, $mime, $fn, $args...)")
            .expect("the binding pattern compiles")
    }

    /// Each site as its name, `literal` or `code`, and the text it replaces.
    fn sites(template: &str) -> Vec<String> {
        compile_rewrite(template, &binder())
            .unwrap_or_else(|err| panic!("{template}: {err}"))
            .sites()
            .iter()
            .map(|site| {
                format!(
                    "{} {} {}",
                    site.name,
                    if site.in_literal { "literal" } else { "code" },
                    &template[site.written.clone()]
                )
            })
            .collect()
    }

    fn refused(template: &str) -> RewriteError {
        compile_rewrite(template, &binder()).expect_err(template)
    }

    // Interpolation decided when a rewrite is compiled.  What is decided when a value is
    // written - the structure check, a non-ASCII value in bytes, a value spanning lines - belongs
    // to the edit.

    #[test]
    fn a_bare_name_in_a_docstring_interpolates() {
        assert_eq!(
            sites(r#""""TODO: document $name.""""#),
            ["name literal $name"]
        );
    }

    #[test]
    fn braced_names_in_a_string_interpolate_beside_code_holes() {
        assert_eq!(
            sites(r#"resource("${scheme}://${host}/v2/${path}", mime_type=$mime)($fn)"#),
            [
                "scheme literal ${scheme}",
                "host literal ${host}",
                "path literal ${path}",
                "mime code $mime",
                "fn code $fn"
            ]
        );
    }

    #[test]
    fn braces_separate_a_name_from_the_text_after_it() {
        assert_eq!(sites(r#""${name}_id""#), ["name literal ${name}"]);
    }

    #[test]
    fn a_name_run_into_the_text_after_it_is_unbound() {
        assert_eq!(
            refused(r#""$name_id""#),
            RewriteError::Unbound {
                spelled: "$name_id".to_owned(),
                offset: 1
            }
        );
    }

    #[test]
    fn a_typo_is_unbound() {
        assert_eq!(
            refused(r#""document $nmae""#),
            RewriteError::Unbound {
                spelled: "$nmae".to_owned(),
                offset: 10
            }
        );
    }

    #[test]
    fn a_dollar_before_anything_but_a_name_or_a_brace_is_text() {
        assert_eq!(sites(r#""costs $5""#), Vec::<String>::new());
    }

    #[test]
    fn a_literal_dollar_before_a_name_nothing_binds_is_unbound() {
        assert!(matches!(
            refused("'echo $HOME'"),
            RewriteError::Unbound { spelled, .. } if spelled == "$HOME"
        ));
        assert!(matches!(
            refused("'echo ${HOME}'"),
            RewriteError::Unbound { spelled, .. } if spelled == "${HOME}"
        ));
    }

    #[test]
    fn a_literal_dollar_before_a_bound_name_interpolates() {
        // The one case the rule leaves silent: renaming the metavariable is the way out.
        assert_eq!(sites("'$name'"), ["name literal $name"]);
    }

    #[test]
    fn raw_and_byte_strings_interpolate() {
        assert_eq!(sites(r#"r"\d+$name""#), ["name literal $name"]);
        assert_eq!(sites(r#"b"key-$name""#), ["name literal $name"]);
    }

    #[test]
    fn an_f_strings_literal_part_interpolates_and_its_field_is_code() {
        assert_eq!(sites(r#"f"{x}: $name""#), ["name literal $name"]);
        assert_eq!(sites(r#"f"{$v!r}""#), ["v code $v"]);
    }

    #[test]
    fn a_comment_and_a_t_strings_literal_part_interpolate() {
        assert_eq!(sites("x  # see $name"), ["name literal $name"]);
        assert_eq!(sites(r#"t"{x}: $name""#), ["name literal $name"]);
    }

    #[test]
    fn a_hole_in_code_is_code() {
        assert_eq!(sites("call($a)"), ["a code $a"]);
    }

    #[test]
    fn a_value_filter_is_refused() {
        assert_eq!(
            refused(r#""${name|upper}""#),
            RewriteError::NotAName {
                spelled: "${name|upper}".to_owned(),
                offset: 1
            }
        );
    }

    #[test]
    fn a_dollar_before_an_f_string_field_is_refused_and_says_how_to_write_it() {
        // In an f-string, Python reads `${...}` as a dollar then a field, but here `${` is always
        // the start of a name in braces; a literal dollar is written as Python spells it.
        let err = refused(r#"f"${$v}""#);
        assert_eq!(
            err,
            RewriteError::NotAName {
                spelled: "${$v}".to_owned(),
                offset: 2
            }
        );
        assert!(err.to_string().contains(r"\x24"), "{err}");
        assert_eq!(sites(r#"f"\x24{$v}""#), ["v code $v"]);
    }

    #[test]
    fn pythons_own_spellings_of_a_literal_dollar_are_untouched() {
        assert_eq!(sites(r"'\x24HOME'"), Vec::<String>::new());
        assert_eq!(sites("'$' 'HOME'"), Vec::<String>::new());
    }

    #[test]
    fn a_name_the_pattern_does_not_bind_is_refused_in_code_too() {
        assert!(matches!(
            refused("call($b)"),
            RewriteError::Unbound { spelled, offset: 5 } if spelled == "$b"
        ));
    }

    #[test]
    fn holes_that_bind_nothing_are_refused() {
        for template in ["call($_)", "call($...)", "call($_...)", "'$_'", "'${_}'"] {
            assert!(
                matches!(refused(template), RewriteError::BindsNothing { .. }),
                "{template}"
            );
        }
    }

    #[test]
    fn dots_after_a_dollar_or_a_name_in_a_string_are_text() {
        assert_eq!(sites(r#""loading$...""#), Vec::<String>::new());
        assert_eq!(sites(r#""called with $args...""#), ["args literal $args"]);
    }

    #[test]
    fn a_sequence_is_written_as_the_pattern_binds_it() {
        assert_eq!(sites("g($args...)"), ["args code $args..."]);
        assert_eq!(
            refused("g($args)"),
            RewriteError::MixedHole {
                name: "args".to_owned(),
                offset: 2,
                sequence: false
            }
        );
        assert_eq!(
            refused("g($a...)"),
            RewriteError::MixedHole {
                name: "a".to_owned(),
                offset: 2,
                sequence: true
            }
        );
    }

    #[test]
    fn braces_round_a_hole_in_code_are_the_same_hole() {
        // Not needed in code, since a name there cannot run into text, but the same spelling
        // means the same thing everywhere.
        assert_eq!(sites("call(${a})"), ["a code ${a}"]);
        assert!(matches!(
            refused("call(${b})"),
            RewriteError::Unbound { spelled, offset: 5 } if spelled == "${b}"
        ));
        // Braces do not make a hole inside a name possible.
        assert!(matches!(
            refused("call(${a}_b)"),
            RewriteError::InsideAName { .. }
        ));
    }

    #[test]
    fn a_name_outside_ascii_is_refused_in_code_and_in_a_string() {
        for (text, spelled) in [
            ("g($é)", "$é"),
            ("g(\"$é\")", "$é"),
            ("g(\"$aé\")", "$aé"),
            ("g(\"${é}\")", "${é}"),
        ] {
            assert!(
                matches!(
                    refused(text),
                    RewriteError::NonAsciiName { spelled: found, offset: _ } if found == spelled
                ),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_name_that_may_capture_nothing_is_refused_where_the_code_cannot_do_without_it() {
        let pattern = compile_pattern("f($~a)").expect("compiles");
        for (template, offset) in [("x = $a", 4), ("h(k=$a)", 4), ("1 < $a == 2", 4)] {
            let err = compile_rewrite(template, &pattern).expect_err(template);
            assert_eq!(
                err,
                RewriteError::CannotBeLeftOut {
                    spelled: "$a".into(),
                    offset
                },
                "{template:?}"
            );
        }
        for template in ["g($a)", "g(1, $a)", "return $a", "1 < $a < 2"] {
            assert!(compile_rewrite(template, &pattern).is_ok(), "{template:?}");
        }
        // A name bound without `~` as well always captures something.
        let both = compile_pattern("f($~a) + g($a)").expect("compiles");
        assert!(compile_rewrite("x = $a", &both).is_ok());
        assert!(matches!(
            refused("g($~aé)"),
            RewriteError::NonAsciiName { spelled, .. } if spelled == "$~aé"
        ));
    }

    #[test]
    fn a_hole_that_may_be_empty_is_written_without_its_tilde() {
        let err = refused("g($~a)");
        assert_eq!(
            err,
            RewriteError::MayBeEmpty {
                spelled: "$~a".into(),
                plain: "$a".into(),
                offset: 2
            }
        );
        assert!(
            err.to_string()
                .starts_with("\"$~a\" is written \"$a\" in a rewrite"),
            "{err}"
        );
        assert!(
            matches!(refused("g(\"$~a...\")"), RewriteError::MayBeEmpty { plain, .. } if plain == "$a...")
        );
        assert!(
            matches!(refused("g($~...)"), RewriteError::MayBeEmpty { plain, .. } if plain == "$...")
        );
    }

    #[test]
    fn a_hole_inside_a_name_is_refused() {
        assert!(matches!(
            refused("import a.$a"),
            RewriteError::InsideAName { .. }
        ));
    }

    #[test]
    fn a_template_with_no_code_compiles_and_says_so() {
        let pattern = compile_pattern("print($a)").expect("compiles");
        for text in ["", "  ", "# only a comment", "# print($a)"] {
            let rewrite = compile_rewrite(text, &pattern).expect(text);
            assert!(!rewrite.has_code(), "{text:?}");
        }
        let commented = compile_rewrite("# print($a)", &pattern).expect("compiles");
        assert_eq!(commented.sites().len(), 1);
        assert!(commented.sites()[0].in_literal);
        assert!(
            compile_rewrite("pass", &pattern)
                .expect("compiles")
                .has_code()
        );
    }

    #[test]
    fn a_template_can_be_a_decorator_alone_as_a_pattern_can() {
        let pattern = compile_pattern("@retry($n)").expect("compiles");
        let rewrite = compile_rewrite("@backoff($n)", &pattern).expect("compiles");
        assert!(rewrite.has_code());
        assert_eq!(rewrite.sites().len(), 1);
        assert!(!rewrite.sites()[0].in_literal);
    }

    #[test]
    fn a_template_that_is_not_python_is_placed_as_written() {
        let err = refused("call($a,, $v)");
        assert!(matches!(err, RewriteError::Invalid { .. }), "{err:?}");
        assert_eq!(err.offset(), Some(8));
    }

    #[test]
    fn every_error_with_a_place_says_where_and_reads_without_it() {
        let err = refused(r#""$nmae""#);
        assert_eq!(err.offset(), Some(1));
        assert!(!err.to_string().contains('1'), "{err}");
    }
}
