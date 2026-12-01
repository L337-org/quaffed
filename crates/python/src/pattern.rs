// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Gavin Lucas

//! A structural pattern in Python - `handle_request($a, $b)` - compiled into an arena with holes.
//!
//! A pattern cannot be parsed as written, because a hole is not Python.  So compiling it takes
//! two stages.  First every `$name`, `$_`, `$name...` and `$...` is replaced by a placeholder
//! identifier, before anything is parsed.  Then the result is parsed as ordinary Python, and the
//! grammar decides: a placeholder that became a node of its own is a hole, and one that landed
//! inside a string literal or a comment is literal text, restored as it was written.
//! `${HOME}` is never claimed, since `${` is not the sigil followed by a name.

use std::fmt::{self, Write as _};
use std::ops::Range;

use quaffed_syntax::{Arena, Builder, Costly, Hole, NodeId, Pattern, hole_name_len};
use ruff_python_parser::Mode;

use crate::lists::lists;
use quaffed_syntax::ParseError;

use crate::parse::{PYTHON, parse_from};

/// Why a pattern could not be compiled.  Each that has a place in the pattern carries it, as a
/// byte offset into the pattern as written, and [`PatternError::offset`] gives it; the message
/// leaves it out, for the caller to place in terms its reader knows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PatternError {
    /// The pattern, with its holes, is not Python.
    Invalid {
        /// What the parser said, verbatim.
        message: String,
        /// Where in the pattern the error starts.
        offset: usize,
    },
    /// `$_...`, which is not a hole: an unbound sequence is written `$...`, so that each
    /// meaning has one spelling.
    UnboundNamedSequence {
        /// Where in the pattern it is.
        offset: usize,
        /// Whether it is `$~_...`, a sequence that may be empty, written `$~...`.
        may_be_empty: bool,
    },
    /// Every part of the pattern is a hole, so there is no shape to match: `$x` alone would
    /// match every node in every file.
    NoShape,
    /// The pattern has no code at all: it is empty, or only whitespace and comments.
    Empty,
    /// The pattern is more than one decorator and nothing else.  One decorator matches any
    /// decorator of its shape; a run of them is not matched, since a definition's decorators
    /// are not marked as a list that a run could stay in.
    SeveralDecorators,
    /// One name is both a hole for one node and a sequence, `$x` and `$x...`, which cannot
    /// both hold.
    MixedHole {
        /// The name.
        name: String,
        /// Where in the pattern its second spelling is.
        offset: usize,
        /// Whether the spelling at `offset` is the sequence, `$x...`, or the single node, `$x`.
        sequence: bool,
    },
    /// A sequence hole starts or ends the pattern's statements, so nothing in the pattern bounds
    /// it on that side and it would take every statement to that edge of the block.
    UnboundedSequence {
        /// The name it binds, or `None` for `$...`.
        name: Option<String>,
        /// Where in the pattern it is.
        offset: usize,
        /// Whether it starts the statements, rather than ending them.
        leading: bool,
    },
    /// A hole for one node that may be empty starts or ends the pattern's statements, so every
    /// match that takes a statement there is found again from the next statement without it.
    EmptyAtEdge {
        /// The hole, as written.
        spelled: String,
        /// Where in the pattern it is.
        offset: usize,
        /// Whether it starts the statements, rather than ending them.
        leading: bool,
    },
    /// Two sequence holes are consecutive items of one list - statements, arguments, elements,
    /// operands - so nothing in the pattern says how many items each takes.
    SequencesTogether {
        /// The second sequence's name, or `None` for `$...`.
        name: Option<String>,
        /// Where in the pattern the second sequence is.
        offset: usize,
        /// Whether items found by their keys stand between them, which divide nothing.
        across_key: bool,
        /// Whether holes for one node that may be empty stand between them, which divide
        /// nothing where they are empty.
        across_empty: bool,
        /// The second sequence, as written.
        spelled: String,
    },
    /// A sequence hole stands where the grammar holds one node rather than a list, such as an
    /// assignment's value or an `assert`'s test.  It would take whatever optional syntax
    /// follows it there as well: `$t = $v...` would match `t = u = 1` with `$v...` as `u = 1`.
    NotInAList {
        /// The hole, as written.
        spelled: String,
        /// Where in the pattern it is.
        offset: usize,
    },
    /// A search that would depend on more than two places at once where it can go more than one
    /// way - where a sequence stops, or where a run of statements starts - each such place
    /// multiplying its work by the length of the block or list it stands in.
    ThirdPlace {
        /// The hole that makes it so, as written: `$x` or `$x...`.
        spelled: String,
        /// Where in the pattern it is.
        offset: usize,
    },
    /// A hole stands inside a name Python reads as one, such as a dotted module name,
    /// `import a.$m`, so it is no node of its own and cannot be a hole.
    InsideAName {
        /// The hole, as written.
        spelled: String,
        /// Where in the pattern it is.
        offset: usize,
    },
    /// A name is used both in an item found by its key, such as a keyword argument with its name
    /// written, that holds a sequence, and in an item before it in the same list.  The found item
    /// is matched first, wherever it stands, and its sequence could bind the name in more than one
    /// way, which the search would not then try for the items before it.
    SharedWithKey {
        /// The hole in the item before it, as written.
        spelled: String,
        /// Where in the pattern it is.
        offset: usize,
    },
    /// A `$` before a name with a letter outside ASCII in it, `$é` or `$aé`, where it is code.  A
    /// hole's name is quaff's, so ASCII whatever the language ([`hole_name_len`]); Python would
    /// read such a name as one identifier, so without this the pattern is only not Python.
    NonAsciiName {
        /// What was written, from `$` to the end of the identifier Python would read.
        spelled: String,
        /// Where in the pattern it is.
        offset: usize,
    },
    /// A hole that may be empty stands where the code cannot leave it out without changing what
    /// is around it, so it could never match nothing: `$t = $~v` without the hole is not Python,
    /// and `$a + $~b` without it is no sum.
    CannotBeLeftOut {
        /// The hole, as written.
        spelled: String,
        /// The same hole without `~`.
        plain: String,
        /// Where in the pattern it is.
        offset: usize,
    },
    /// The pattern is longer than an arena's offsets reach.
    TooLong(quaffed_syntax::TooLong),
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PatternError::Invalid { message, .. } => {
                write!(f, "the pattern is not Python: {message}")
            }
            PatternError::UnboundNamedSequence { may_be_empty, .. } => {
                unbound_named(f, *may_be_empty)
            }
            PatternError::NoShape => f.write_str(
                "the pattern is only holes, so it has no shape to match: write the code around \
                 them, as in \"handle_request($a, $b)\"",
            ),
            PatternError::MixedHole { name, sequence, .. } => {
                let (first, here) = if *sequence {
                    ("one node", "a sequence")
                } else {
                    ("a sequence", "one node")
                };
                write!(
                    f,
                    "\"${name}\" is used for {first} and, here, for {here}: a name is one or the \
                     other, so give the sequence a name of its own"
                )
            }
            PatternError::Empty => {
                f.write_str("the pattern has no code in it, only whitespace or comments")
            }
            PatternError::SeveralDecorators => f.write_str(
                "the pattern is several decorators, and only one decorator at a time can be \
                 matched on its own: write one statement for each, or the definition they \
                 decorate after them",
            ),
            PatternError::UnboundedSequence { name, leading, .. } => {
                let spelled = format!("${}...", name.as_deref().unwrap_or(""));
                let (role, edge, put) = if *leading {
                    ("starts", "the start", "before")
                } else {
                    ("ends", "the end", "after")
                };
                write!(
                    f,
                    "\"{spelled}\" {role} the pattern's statements, so nothing bounds it and it would \
                     take every statement to {edge} of the block: put a statement {put} it, so that \
                     code stands on both sides, as \"$body...\" does between \"open_db()\" and \
                     \"close_db()\" on lines of their own"
                )
            }
            PatternError::EmptyAtEdge {
                spelled, leading, ..
            } => at_edge(f, spelled, *leading),
            PatternError::SequencesTogether {
                spelled,
                across_key,
                across_empty,
                ..
            } => together(f, spelled, *across_key, *across_empty),
            PatternError::NotInAList { spelled, .. } => {
                let single = match spelled.trim_end_matches("...") {
                    "$" => "$_",
                    single => single,
                };
                write!(
                    f,
                    "\"{spelled}\" stands where the code holds one node, not a list of them, so it \
                     cannot be a sequence: it would take whatever follows it there as well, as \
                     \"$t = $v...\" would match \"t = u = 1\" with \"$v...\" as \"u = 1\".  Use a \
                     hole for one node, \"{single}\""
                )
            }
            PatternError::ThirdPlace { spelled, .. } => write!(
                f,
                "\"{spelled}\" makes a search depend on a third place at once where it can go more \
                 than one way - where a sequence stops, or where a run of statements starts - and \
                 each such place multiplies the work of a search by the length of the block or list \
                 it stands in, so a pattern may depend on two: give one of the names used twice a \
                 name of its own"
            ),
            PatternError::InsideAName { spelled, .. } => write!(
                f,
                "\"{spelled}\" stands inside a name Python reads as one, such as a dotted module \
                 name, so it cannot be a hole of its own: a hole can stand for the whole name, \
                 as in \"import $m\", but not for part of it"
            ),
            PatternError::SharedWithKey { spelled, .. } => write!(
                f,
                "\"{spelled}\" is also used in an item after it that is found by its key wherever \
                 it stands, such as a keyword argument with its name written, and that item holds \
                 a sequence, which could bind the name in more than one way: give one of the two \
                 a name of its own"
            ),
            PatternError::NonAsciiName { spelled, .. } => not_ascii(f, spelled),
            PatternError::CannotBeLeftOut { spelled, plain, .. } => {
                cannot_be_left_out(f, spelled, plain)
            }
            PatternError::TooLong(err) => err.fmt(f),
        }
    }
}

/// The message of [`PatternError::UnboundNamedSequence`], for `$~_...` where `may_be_empty`.
fn unbound_named(f: &mut fmt::Formatter<'_>, may_be_empty: bool) -> fmt::Result {
    f.write_str(if may_be_empty {
        "\"$~_...\" is not a hole: a sequence that may be empty and binds nothing is written \
         \"$~...\""
    } else {
        "\"$_...\" is not a hole: a sequence that binds nothing is written \"$...\""
    })
}

/// The message of [`PatternError::EmptyAtEdge`] for `spelled`, which starts the statements where
/// `leading`, and otherwise ends them.
fn at_edge(f: &mut fmt::Formatter<'_>, spelled: &str, leading: bool) -> fmt::Result {
    let role = if leading { "starts" } else { "ends" };
    let plain = spelled.replacen("$~", "$", 1);
    write!(
        f,
        "\"{spelled}\" {role} the pattern's statements and may be empty, so every match where it \
         takes a statement would be found again without it, a statement along: write \"{plain}\", \
         or leave the hole out"
    )
}

/// The message of [`PatternError::CannotBeLeftOut`] for `spelled`, written `plain` without `~`.
fn cannot_be_left_out(f: &mut fmt::Formatter<'_>, spelled: &str, plain: &str) -> fmt::Result {
    write!(
        f,
        "\"{spelled}\" may be empty, but the code cannot leave out what stands there without \
         changing what is around it, so it would never match nothing: write \"{plain}\", which \
         matches something there, or put the hole where the code can do without it, such as \
         among a call's arguments"
    )
}

/// The message for `spelled`, a `$` before a name with a letter outside ASCII in it.
pub(crate) fn not_ascii(f: &mut fmt::Formatter<'_>, spelled: &str) -> fmt::Result {
    write!(
        f,
        "\"{spelled}\" is not a hole: a hole's name is ASCII letters, digits and \"_\", not \
         starting with a digit, whatever language the code is in"
    )
}

/// The length of what `text`, starting at a `$`, spells as a hole whose name has a letter outside
/// ASCII in it, as Python would read the identifier after the `$` and any `~`: `$é`, `$aé`,
/// `${é}`, `$~é`.  Zero if it spells no such thing.
pub(crate) fn non_ascii_name(text: &str) -> usize {
    let Some(rest) = text.strip_prefix('$') else {
        return 0;
    };
    if let Some(after) = rest.strip_prefix('~') {
        let length = non_ascii_name(&format!("${after}"));
        return if length > 0 { length + 1 } else { 0 };
    }
    let braced = rest.starts_with('{');
    let rest = if braced { &rest[1..] } else { rest };
    let ascii = hole_name_len(rest);
    let mut chars = rest[ascii..].char_indices();
    let runs_on = |c: char| {
        !c.is_ascii()
            && if ascii == 0 {
                unicode_ident::is_xid_start(c)
            } else {
                unicode_ident::is_xid_continue(c)
            }
    };
    if !chars.next().is_some_and(|(_, c)| runs_on(c)) {
        return 0;
    }
    let end = rest[ascii..]
        .char_indices()
        .find(|(_, c)| !unicode_ident::is_xid_continue(*c))
        .map_or(rest.len(), |(i, _)| ascii + i);
    let end = if braced && rest[end..].starts_with('}') {
        end + 1
    } else {
        end
    };
    1 + usize::from(braced) + end
}

/// The message of [`PatternError::SequencesTogether`] for the second sequence, `spelled`.
fn together(
    f: &mut fmt::Formatter<'_>,
    spelled: &str,
    across_key: bool,
    across_empty: bool,
) -> fmt::Result {
    if across_empty {
        write!(
            f,
            "\"{spelled}\" stands with another sequence in the same list wherever what is \
             between them is empty, as a hole written with \"~\" may be, and then nothing says \
             how many items each takes: put between them an item that is always there, or use \
             one sequence"
        )
    } else if across_key {
        write!(
            f,
            "\"{spelled}\" stands with another sequence in the same list, since what is between \
             them is found by its key wherever it stands, as a keyword argument with its name \
             written is, and so divides nothing: use one sequence, as in \"f($..., key=$v)\", \
             which finds the key in any place"
        )
    } else {
        write!(
            f,
            "\"{spelled}\" is the next item after another sequence in the same list, so nothing \
             says how many items each takes: use one sequence, or put an item between them"
        )
    }
}

impl PatternError {
    /// Where in the pattern as written the error is, as a byte offset, if it has a place.
    #[must_use]
    pub fn offset(&self) -> Option<usize> {
        match self {
            PatternError::Invalid { offset, .. }
            | PatternError::UnboundNamedSequence { offset, .. }
            | PatternError::MixedHole { offset, .. }
            | PatternError::UnboundedSequence { offset, .. }
            | PatternError::EmptyAtEdge { offset, .. }
            | PatternError::SequencesTogether { offset, .. }
            | PatternError::NotInAList { offset, .. }
            | PatternError::ThirdPlace { offset, .. }
            | PatternError::InsideAName { offset, .. }
            | PatternError::SharedWithKey { offset, .. }
            | PatternError::NonAsciiName { offset, .. }
            | PatternError::CannotBeLeftOut { offset, .. } => Some(*offset),
            PatternError::NoShape
            | PatternError::Empty
            | PatternError::SeveralDecorators
            | PatternError::TooLong(_) => None,
        }
    }
}

impl std::error::Error for PatternError {}

/// One stretch of the pattern the substitution claimed: where it was written, and the hole it
/// asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Claim {
    pub(crate) written: Range<usize>,
    pub(crate) hole: Hole,
}

/// `text`, a structural pattern in Python, compiled.  It is parsed as a single expression if it
/// is one, and otherwise as statements; a decorator alone, which is neither, is parsed with a
/// definition after it to decorate, and lifted out of it to match any decorator of its shape.
///
/// # Errors
///
/// Returns a [`PatternError`] if the pattern is not Python, has no code at all, spells a hole
/// `$_...`, uses one name for a node and a sequence, puts a hole inside a name Python reads as
/// one, is nothing but holes, starts or ends a run of statements with a sequence hole, puts a
/// sequence hole where the code holds one node or beside another in one list, is several
/// decorators alone, is too costly to search ([`Pattern::costly`]), shares a name with an item
/// found by its key ([`Pattern::shared_with_key`]), or is too long.
/// Nothing partial is returned.
///
/// # Panics
///
/// If putting literal text back inside a string or comment moved a hole, which would mean the
/// grammar let a string's content change the pattern's shape: a defect, not an input.
pub fn compile_pattern(text: &str) -> Result<Pattern, PatternError> {
    // A name outside ASCII is no hole, so it is left in the text and Python refuses the `$`
    // before it: that is said as what it is.
    compile(text).map_err(|err| match err {
        PatternError::Invalid { offset, .. } if non_ascii_name(&text[offset..]) > 0 => {
            PatternError::NonAsciiName {
                spelled: text[offset..offset + non_ascii_name(&text[offset..])].to_owned(),
                offset,
            }
        }
        err => err,
    })
}

fn compile(text: &str) -> Result<Pattern, PatternError> {
    let claims = claim(text);
    let placeholder = placeholder_stem(text);
    // First parse: every claim a placeholder, to learn which of them the grammar makes nodes.
    let (starred, first, (mode, arena)) = starred_where_refused(
        text,
        &claims,
        &placeholder,
        parse_pattern,
        |(_, arena), range| node_spanning(arena, range).is_some(),
    )
    .map_err(|(err, substituted)| invalid(err, &substituted))?;
    let is_hole: Vec<bool> = first
        .placeholders
        .iter()
        .map(|range| node_spanning(&arena, range).is_some())
        .collect();
    // A claim no node spans is literal text inside a string or a comment, unless it is a token of
    // its own outside any string: then it is code, part of a name Python reads as one, and
    // restoring it would only give a parse error about a `$`.  An f-string's literal text can
    // be a token of its own too, but a literal node spans it.
    for ((claim, range), hole) in claims.iter().zip(&first.placeholders).zip(&is_hole) {
        let own_token = arena
            .tokens_in(range.clone())
            .iter()
            .any(|token| arena.token_range(token) == *range);
        let literal = arena.nodes().any(|node| {
            arena.range(node) == *range && LITERAL_TEXT.contains(&arena.kind(node).name())
        });
        if !hole && own_token && !literal {
            return Err(PatternError::InsideAName {
                spelled: text[claim.written.clone()].to_owned(),
                offset: claim.written.start,
            });
        }
    }
    holes_spelt_well(text, &claims, &is_hole)?;
    // Second parse: a literal claim restored as written, so the pattern matches that text.  A
    // string or comment's content takes no part in the structure, so the shape is unchanged.
    let second = substitute(text, &claims, |i| is_hole[i], &starred, &placeholder);
    let arena = match mode {
        Parsed::Plain(mode) => parse_as(&second.text, mode)
            .map_err(|err| invalid(err, &second))?
            .into_owned(),
        Parsed::Decorators => decorated(&second.text).map_err(|err| invalid(err, &second))?,
    };
    let placed: Vec<(NodeId, &Claim)> = claims
        .iter()
        .zip(&is_hole)
        .filter(|(_, hole)| **hole)
        .zip(&second.placeholders)
        .map(|((claim, _), range)| {
            let node = node_spanning(&arena, range)
                .expect("restoring literal text inside a string or comment moved a hole");
            (node, claim)
        })
        .collect();
    // Read before a decorator is lifted out of what it decorates, while the holes' ranges are
    // still those of the text just parsed.
    let misplaced_sequence = sequence_out_of_place(text, mode, &second, &arena, &placed)?;
    let leaving = leaving_out(text, mode, &second, &arena, &placed)?;
    let mut vanishing = leaving.vanishing;
    let mut holes: Vec<(NodeId, Hole)> = placed
        .iter()
        .map(|(node, claim)| (*node, claim.hole.clone()))
        .collect();
    let mut placed = placed;
    let arena = if mode == Parsed::Decorators {
        lift_decorator(&arena, &mut holes, &mut placed, &mut vanishing)?
    } else {
        arena
    };
    let content: Vec<NodeId> = arena.children(arena.root()).collect();
    if content.is_empty() {
        return Err(PatternError::Empty);
    }
    if content
        .iter()
        .all(|node| holes.iter().any(|(hole, _)| hole == node))
    {
        return Err(PatternError::NoShape);
    }
    let first = content[0];
    let items = flagged(&placed, &leaving.items);
    let pattern = Pattern::new(arena, holes)
        .with_items(items)
        .with_vanishing(vanishing);
    if let Some(err) = unbounded(text, &pattern, &placed, first) {
        return Err(err);
    }
    if let Some(err) = misplaced_sequence {
        return Err(err);
    }
    if let Some(err) = leaving.refused {
        return Err(err);
    }
    if let Some(node) = pattern.shared_with_key() {
        let (_, claim) = placed
            .iter()
            .find(|(hole, _)| *hole == node)
            .expect("a name shared with a found item is one of the pattern's holes");
        return Err(PatternError::SharedWithKey {
            spelled: text[claim.written.clone()].to_owned(),
            offset: claim.written.start,
        });
    }
    match pattern.costly() {
        Some(costly) => Err(too_costly(text, costly, &placed)),
        None => Ok(pattern),
    }
}

/// Why `pattern`, compiled from `text` with its holes `placed`, is refused for a hole at the
/// start or end of its statements, the first of which is `first`, if it is
/// ([`Pattern::unbounded_sequence`]).
fn unbounded(
    text: &str,
    pattern: &Pattern,
    placed: &[(NodeId, &Claim)],
    first: NodeId,
) -> Option<PatternError> {
    let node = pattern.unbounded_sequence()?;
    let (_, claim) = placed
        .iter()
        .find(|(hole, _)| *hole == node)
        .expect("an unbounded sequence is one of the pattern's holes");
    let (offset, leading) = (claim.written.start, node == first);
    Some(if claim.hole.sequence {
        PatternError::UnboundedSequence {
            name: claim.hole.name.clone(),
            offset,
            leading,
        }
    } else {
        PatternError::EmptyAtEdge {
            spelled: text[claim.written.clone()].to_owned(),
            offset,
            leading,
        }
    })
}

/// The claims a parse needs starred, each with its star, the text parsed and what it parsed to;
/// or the first parse's error, with the text it was made in.
pub(crate) type Starred<T> =
    Result<(Vec<(usize, &'static str)>, Substituted, T), (ParseError, Substituted)>;

/// `text`, a pattern or a rewrite with `claims` replaced by placeholders on `stem`, parsed by
/// `parse`, with the claims starred that it needs so that a hole stands where Python allows no
/// plain name but a hole means something a reader understands (principle 9).  `spans` says
/// whether a node of a parse spans a range of its text exactly.
///
/// - Python refuses a positional argument after a keyword argument, but a hole there stands for
///   arguments of any kind, and a keyword argument is found by its name wherever it stands.  So
///   where Ruff refuses an argument as following a keyword argument and a placeholder stands
///   there, it is starred with `*`, which Python allows anywhere among a call's arguments.
/// - A dict's entries are `key: value` or `**mapping`, so a hole standing for an entry, or a
///   sequence of them, is no entry as written.  Where the text is not Python and starring a
///   placeholder with `**` makes it Python, or moves the first error later, the star is tried.
///   A hole alone in braces, `{$e}`, is Python already: a set of one element, as Python reads it.
///
/// The stars are kept only where the text then parses with a node spanning each starred
/// placeholder, star and all, so that each is a hole: an argument or an entry.  Otherwise a star
/// only made a mistyped text Python some other way - `f(x $b)` read as `f(x **b)` - and the error
/// is the unstarred parse's, the one the text as written earns.  Each pass tries one more star,
/// so there are no more passes than claims.
pub(crate) fn starred_where_refused<T>(
    text: &str,
    claims: &[Claim],
    stem: &str,
    parse: impl Fn(&str) -> Result<T, ParseError>,
    spans: impl Fn(&T, &Range<usize>) -> bool,
) -> Starred<T> {
    let unstarred_error = || {
        let first = substitute(text, claims, |_| true, &[], stem);
        match parse(&first.text) {
            Err(err) => (err, first),
            Ok(_) => unreachable!("only text that failed to parse is starred"),
        }
    };
    let mut starred: Vec<(usize, &'static str)> = Vec::new();
    loop {
        let substituted = substitute(text, claims, |_| true, &starred, stem);
        let (message, offset) = match parse(&substituted.text) {
            Ok(parsed) => {
                let holes = starred
                    .iter()
                    .all(|(at, _)| spans(&parsed, &substituted.placeholders[*at]));
                return if holes {
                    Ok((starred, substituted, parsed))
                } else {
                    Err(unstarred_error())
                };
            }
            Err(ParseError::Invalid { message, offset }) => (message, offset),
            Err(err) => return Err((err, substituted)),
        };
        let unstarred = |at: &usize| !starred.iter().any(|(earlier, _)| earlier == at);
        if message == "Positional argument cannot follow keyword argument"
            && let Some(at) = substituted
                .placeholders
                .iter()
                .position(|range| range.start == offset)
                .filter(unstarred)
        {
            starred.push((at, "*"));
            continue;
        }
        // Offsets are compared in the text as written, since a star moves the text after it.
        let refused_at = substituted.written_offset(offset);
        let entry = (0..claims.len()).filter(unstarred).find(|&at| {
            let mut tried = starred.clone();
            tried.push((at, "**"));
            let trial = substitute(text, claims, |_| true, &tried, stem);
            match parse(&trial.text) {
                Ok(_) => true,
                Err(ParseError::Invalid { offset: later, .. }) => {
                    trial.written_offset(later) > refused_at
                }
                Err(ParseError::TooLong(_)) => false,
            }
        });
        match entry {
            Some(at) => starred.push((at, "**")),
            None => return Err(unstarred_error()),
        }
    }
}

/// Why a pattern is too costly to search, as the error that places it in `text`, the pattern as
/// written.
fn too_costly(text: &str, costly: Costly, placed: &[(NodeId, &Claim)]) -> PatternError {
    let node = match costly {
        Costly::Together(node) | Costly::ThirdPlace(node) => node,
    };
    let (_, claim) = placed
        .iter()
        .find(|(hole, _)| *hole == node)
        .expect("a costly run is named by one of the pattern's holes");
    let offset = claim.written.start;
    match costly {
        Costly::Together(_) => PatternError::SequencesTogether {
            name: claim.hole.name.clone(),
            offset,
            across_key: false,
            across_empty: false,
            spelled: text[claim.written.clone()].to_owned(),
        },
        Costly::ThirdPlace(_) => PatternError::ThirdPlace {
            spelled: text[claim.written.clone()].to_owned(),
            offset,
        },
    }
}

/// The first sequence hole, in the order written, that is not an item of one of the lists in
/// `parsed`, the pattern `text` as `arena` was parsed from it in `mode`, or that is the item after
/// another sequence hole in one of them.  A hole is an item where its node's range is the item's,
/// as for a statement, whose hole is the statement around the name.
fn sequence_out_of_place(
    text: &str,
    mode: Parsed,
    parsed: &Substituted,
    arena: &Arena<'_>,
    placed: &[(NodeId, &Claim)],
) -> Result<Option<PatternError>, PatternError> {
    let lists = lists_in(mode, parsed)?;
    let mut sequences: Vec<&(NodeId, &Claim)> = placed
        .iter()
        .filter(|(_, claim)| claim.hole.sequence)
        .collect();
    sequences.sort_by_key(|(_, claim)| claim.written.start);
    for (node, claim) in sequences {
        let range = arena.range(*node);
        let place = lists.iter().find_map(|list| {
            list.iter()
                .position(|item| *item == range)
                .map(|at| (list, at))
        });
        let spelled = text[claim.written.clone()].to_owned();
        let offset = claim.written.start;
        let Some((list, at)) = place else {
            return Ok(Some(PatternError::NotInAList { spelled, offset }));
        };
        // An item found by its key is matched wherever it stands, so it divides nothing.
        let found_by_key = |item: &Range<usize>| {
            arena.nodes().any(|node| {
                arena.range(node) == *item
                    && arena.key(node).is_some_and(|key| {
                        let key = arena.range(key);
                        !placed.iter().any(|(hole, _)| {
                            let range = arena.range(*hole);
                            key.start <= range.start && range.end <= key.end
                        })
                    })
            })
        };
        // So may a hole for one node that may be empty, which divides nothing where it is.
        let may_be_empty = |item: &Range<usize>| {
            placed.iter().any(|(hole, claim)| {
                claim.hole.may_be_empty && !claim.hole.sequence && arena.range(*hole) == *item
            })
        };
        let before = list[..at]
            .iter()
            .rev()
            .position(|item| !found_by_key(item) && !may_be_empty(item));
        let skipped = before.map_or(&list[..0], |skipped| &list[at - skipped..at]);
        let across_key = skipped.iter().any(&found_by_key);
        let across_empty = skipped.iter().any(&may_be_empty);
        let before = before.map(|skipped| &list[at - 1 - skipped]);
        let after_sequence = before.is_some_and(|before| {
            placed
                .iter()
                .any(|(other, earlier)| earlier.hole.sequence && arena.range(*other) == *before)
        });
        if after_sequence {
            return Ok(Some(PatternError::SequencesTogether {
                name: claim.hole.name.clone(),
                offset,
                across_key,
                across_empty,
                spelled,
            }));
        }
    }
    Ok(None)
}

/// The nodes of the holes in `placed` that `flags` marks, one flag for each.
fn flagged(placed: &[(NodeId, &Claim)], flags: &[bool]) -> Vec<NodeId> {
    placed
        .iter()
        .zip(flags)
        .filter_map(|((node, _), flag)| flag.then_some(*node))
        .collect()
}

/// The lists in `parsed`, the pattern parsed in `mode`, as [`lists`] gives them.
fn lists_in(mode: Parsed, parsed: &Substituted) -> Result<Vec<Vec<Range<usize>>>, PatternError> {
    match mode {
        Parsed::Plain(mode) => lists(&parsed.text, mode),
        Parsed::Decorators => lists(&format!("{}{DECORATED}", parsed.text), Mode::Module),
    }
    .map_err(|err| invalid(err, parsed))
}

/// What the code is without some of a pattern's holes, as Python parses it: what a match
/// that leaves out a hole that may be empty compares with.
struct LeavingOut {
    /// For each hole placed, whether it may be empty and is an item of a list, which takes a
    /// separator with it where it is left out ([`Pattern::is_item`]).
    items: Vec<bool>,
    /// The nodes Python leaves out where every hole in them is left out, such as a class's
    /// brackets with no bases, `class C():` being `class C:` ([`Pattern::vanishes`]).
    vanishing: Vec<NodeId>,
    /// The first hole that may be empty that the code cannot leave out without changing what
    /// is around it, if any.
    refused: Option<PatternError>,
}

/// Works out [`LeavingOut`] for `arena`, the pattern `text` parsed in `mode` from `parsed`, with
/// its holes `placed`, by asking Python's parser: each hole that may be empty is cut from the
/// text, with the separator before it where it is an item of a list, or failing one the
/// separator after it, and the rest parsed.  The rest must be the same tree less the hole, or
/// less the node around it that held only the hole, which then vanishes.  Otherwise the code
/// cannot leave it out: `$t = $~v` leaves `$t =`, which is not Python, and `$a + $~b` leaves
/// `$a`, which is no sum.  A node of several holes, all of which may be empty, is cut whole too,
/// to learn whether it vanishes.
fn leaving_out(
    text: &str,
    mode: Parsed,
    parsed: &Substituted,
    arena: &Arena<'_>,
    placed: &[(NodeId, &Claim)],
) -> Result<LeavingOut, PatternError> {
    let lists = lists_in(mode, parsed)?;
    let shape = |text: &str| -> Option<Vec<&'static str>> {
        let arena = match mode {
            Parsed::Plain(mode) => parse_as(text, mode).ok()?.into_owned(),
            Parsed::Decorators => decorated(text).ok()?,
        };
        Some(arena.nodes().map(|node| arena.kind(node).name()).collect())
    };
    let without = |gone: NodeId| -> Vec<&'static str> {
        let outer = arena.range(gone);
        arena
            .nodes()
            .filter(|&node| {
                let range = arena.range(node);
                !(node >= gone && outer.start <= range.start && range.end <= outer.end)
            })
            .map(|node| arena.kind(node).name())
            .collect()
    };
    let parent = |child: NodeId| {
        arena
            .nodes()
            .find(|&node| arena.children(node).any(|c| c == child))
    };
    let cut = |range: Range<usize>| {
        format!(
            "{}{}",
            &parsed.text[..range.start],
            &parsed.text[range.end..]
        )
    };
    let empty = |node: NodeId| {
        placed
            .iter()
            .any(|(hole, claim)| *hole == node && claim.hole.may_be_empty)
    };
    let mut out = LeavingOut {
        items: Vec::with_capacity(placed.len()),
        vanishing: Vec::new(),
        refused: None,
    };
    for (node, claim) in placed {
        let range = arena.range(*node);
        let place = lists.iter().find_map(|list| {
            list.iter()
                .position(|item| *item == range)
                .map(|at| (list, at))
        });
        // An item whose separators differ, as a comparison's operators may, is no item: leaving
        // it out with either would change the operator that joins what is left.
        let place = place.filter(|&(list, at)| alike_separators(&parsed.text, list, at));
        out.items.push(claim.hole.may_be_empty && place.is_some());
        if !claim.hole.may_be_empty || out.refused.is_some() {
            continue;
        }
        let span = match place {
            Some((list, at)) if at > 0 => list[at - 1].end..range.end,
            Some((list, at)) if at + 1 < list.len() => range.start..list[at + 1].start,
            _ => range.clone(),
        };
        let left = shape(&cut(span));
        let alone = parent(*node).filter(|&up| arena.children(up).count() == 1);
        if left.as_ref() == Some(&without(*node)) {
            continue;
        }
        if let Some(up) = alone
            && left.as_ref() == Some(&without(up))
        {
            out.vanishing.push(up);
            continue;
        }
        let spelled = text[claim.written.clone()].to_owned();
        out.refused = Some(PatternError::CannotBeLeftOut {
            plain: spelled.replacen("$~", "$", 1),
            spelled,
            offset: claim.written.start,
        });
    }
    // A node of several holes, every one of which may be empty, cut whole.
    for node in arena.nodes() {
        let children: Vec<NodeId> = arena.children(node).collect();
        if children.len() < 2 || !children.iter().all(|&child| empty(child)) {
            continue;
        }
        let span = arena.range(children[0]).start..arena.range(children[children.len() - 1]).end;
        if shape(&cut(span)).as_ref() == Some(&without(node)) {
            out.vanishing.push(node);
        }
    }
    Ok(out)
}

/// Whether the separators on either side of `list`'s item at `at`, in `text`, are the same, so
/// that leaving the item out with either leaves the same code: always, where it has a neighbour
/// on one side only.  Compared without layout or comments.
pub(crate) fn alike_separators(text: &str, list: &[Range<usize>], at: usize) -> bool {
    let bare = |range: Range<usize>| -> String {
        text[range]
            .lines()
            .map(|line| line.split('#').next().unwrap_or(""))
            .flat_map(str::split_whitespace)
            .collect()
    };
    match (at.checked_sub(1), list.get(at + 1)) {
        (Some(before), Some(after)) => {
            bare(list[before].end..list[at].start) == bare(list[at].end..after.start)
        }
        _ => true,
    }
}

/// The decorator of `arena`, a pattern of one decorator parsed with a definition after it to
/// decorate, lifted out of that definition to be the pattern's only content, with `holes` and
/// `placed` renumbered to match.
fn lift_decorator(
    arena: &Arena<'static>,
    holes: &mut [(NodeId, Hole)],
    placed: &mut [(NodeId, &Claim)],
    vanishing: &mut Vec<NodeId>,
) -> Result<Arena<'static>, PatternError> {
    let definition = arena
        .children(arena.root())
        .next()
        .expect("a decorated definition parsed");
    let decorators: Vec<NodeId> = arena
        .children(definition)
        .filter(|&node| arena.kind(node).name() == "Decorator")
        .collect();
    if decorators.len() > 1 {
        return Err(PatternError::SeveralDecorators);
    }
    let (lifted, ids) = arena.lifted(&decorators);
    let id = |node: NodeId| {
        ids.iter()
            .find(|(old, _)| *old == node)
            .map(|(_, new)| *new)
            .expect("every hole of a decorator pattern is in the decorator")
    };
    for (node, _) in holes.iter_mut() {
        *node = id(*node);
    }
    for (node, _) in placed.iter_mut() {
        *node = id(*node);
    }
    // A node outside the decorator, which only the definition after it held, is no part of it.
    *vanishing = vanishing
        .iter()
        .filter_map(|old| ids.iter().find(|(o, _)| o == old).map(|(_, new)| *new))
        .collect();
    Ok(lifted.into_owned())
}

/// Refuses `$_...`, and one name used both for one node and for a sequence, among the claims the
/// grammar made holes: in a string or a comment either is the literal text it is.
fn holes_spelt_well(text: &str, claims: &[Claim], is_hole: &[bool]) -> Result<(), PatternError> {
    let holes: Vec<&Claim> = claims
        .iter()
        .zip(is_hole)
        .filter_map(|(claim, hole)| hole.then_some(claim))
        .collect();
    for (at, claim) in holes.iter().enumerate() {
        if matches!(&text[claim.written.clone()], "$_..." | "$~_...") {
            return Err(PatternError::UnboundNamedSequence {
                offset: claim.written.start,
                may_be_empty: claim.hole.may_be_empty,
            });
        }
        if let Some(name) = &claim.hole.name
            && holes[..at].iter().any(|earlier| {
                earlier.hole.name.as_ref() == Some(name)
                    && earlier.hole.sequence != claim.hole.sequence
            })
        {
            return Err(PatternError::MixedHole {
                name: name.clone(),
                offset: claim.written.start,
                sequence: claim.hole.sequence,
            });
        }
    }
    Ok(())
}

/// Every hole the pattern spells, in order, before anything is parsed: what the grammar makes of
/// each, and so whether the rules for holes apply to it, is learnt only from the parse.
fn claim(text: &str) -> Vec<Claim> {
    let mut claims = Vec::new();
    let mut at = 0;
    while let Some(found) = text[at..].find('$') {
        let start = at + found;
        let mut end = start + 1;
        // `~` after the sigil marks a hole that may be empty, only where a hole follows it.
        let may_be_empty = text[end..].starts_with('~')
            && (text[end + 1..].starts_with("...") || hole_name_len(&text[end + 1..]) > 0);
        if may_be_empty {
            end += 1;
        }
        let name = if text[end..].starts_with("...") {
            None
        } else {
            let length = hole_name_len(&text[end..]);
            if length == 0 {
                // Not the sigil followed by a name or `...` - a bare `$`, or `${` - so it is
                // left for the parser, as written.
                at = end;
                continue;
            }
            let name = &text[end..end + length];
            end += length;
            Some(name)
        };
        let sequence = text[end..].starts_with("...");
        if sequence {
            end += 3;
        }
        claims.push(Claim {
            written: start..end,
            hole: Hole {
                name: name.filter(|n| *n != "_").map(str::to_owned),
                sequence,
                may_be_empty,
            },
        });
        at = end;
    }
    claims
}

/// A stem for placeholders that the pattern does not already contain, so a placeholder can
/// never be confused with a name the pattern wrote.
pub(crate) fn placeholder_stem(text: &str) -> String {
    let mut stem = String::from("__quaff_hole");
    while text.contains(&stem) {
        stem.push('_');
    }
    stem
}

/// The pattern with some claims replaced by placeholders, and where each placeholder landed.
pub(crate) struct Substituted {
    pub(crate) text: String,
    /// The placeholders' ranges in `text`, in the order of the claims they replaced.
    pub(crate) placeholders: Vec<Range<usize>>,
    /// For each claim replaced, its range written and its range in `text`, to map an offset
    /// in `text` back to the pattern as written.
    moves: Vec<(Range<usize>, Range<usize>)>,
}

/// `text` with each claim `replace` picks replaced by a placeholder, and the claims in `starred`
/// by one with `*` before it, which stands among a call's arguments where Python allows no plain
/// one ([`starred_where_refused`]).  A starred placeholder's range takes in its `*`, so that the
/// node spanning it is the argument, not the name inside it.
pub(crate) fn substitute(
    text: &str,
    claims: &[Claim],
    replace: impl Fn(usize) -> bool,
    starred: &[(usize, &str)],
    stem: &str,
) -> Substituted {
    let mut out = String::with_capacity(text.len() + claims.len() * 16);
    let mut placeholders = Vec::new();
    let mut moves = Vec::new();
    let mut copied = 0;
    for (i, claim) in claims.iter().enumerate() {
        if !replace(i) {
            continue;
        }
        out.push_str(&text[copied..claim.written.start]);
        let start = out.len();
        if let Some((_, star)) = starred.iter().find(|(at, _)| *at == i) {
            out.push_str(star);
        }
        write!(out, "{stem}{i}").expect("writing to a String cannot fail");
        placeholders.push(start..out.len());
        moves.push((claim.written.clone(), start..out.len()));
        copied = claim.written.end;
    }
    out.push_str(&text[copied..]);
    Substituted {
        text: out,
        placeholders,
        moves,
    }
}

impl Substituted {
    /// The offset in the pattern as written of `offset` in the substituted text: the start of
    /// the hole it falls inside, if it does.
    pub(crate) fn written_offset(&self, offset: usize) -> usize {
        let mut shift: isize = 0;
        for (written, placed) in &self.moves {
            if offset < placed.start {
                break;
            }
            if offset < placed.end {
                return written.start;
            }
            shift = to_isize(written.end) - to_isize(placed.end);
        }
        usize::try_from(to_isize(offset) + shift).expect("an offset inside the pattern")
    }
}

fn to_isize(value: usize) -> isize {
    isize::try_from(value).expect("a pattern shorter than isize::MAX")
}

fn invalid(err: ParseError, substituted: &Substituted) -> PatternError {
    match err {
        ParseError::Invalid { message, offset } => PatternError::Invalid {
            message,
            offset: substituted.written_offset(offset),
        },
        ParseError::TooLong(err) => PatternError::TooLong(err),
    }
}

/// How a pattern was parsed: as itself, in a mode, or as decorators alone, with a definition after
/// them to decorate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Parsed {
    Plain(Mode),
    Decorators,
}

/// What a pattern of decorators alone is parsed with after it, so that they decorate something.
pub(crate) const DECORATED: &str = "\ndef _():\n    pass\n";

/// `text`, a pattern, parsed as [`parse_either`] parses it, or, where it is not Python and
/// starts with a decorator, parsed with a definition after it for the decorators to decorate.
/// An error is the pattern's own, as written.
fn parse_pattern(text: &str) -> Result<(Parsed, Arena<'static>), ParseError> {
    match parse_either(text) {
        Ok((mode, arena)) => Ok((Parsed::Plain(mode), arena.into_owned())),
        Err(err) if text.trim_start().starts_with('@') => decorated(text)
            .map(|arena| (Parsed::Decorators, arena))
            .map_err(|_| err),
        Err(err) => Err(err),
    }
}

/// `text`, decorators alone, parsed with a definition after them to decorate.
fn decorated(text: &str) -> Result<Arena<'static>, ParseError> {
    let whole = format!("{text}{DECORATED}");
    parse_as(&whole, Mode::Module).map(Arena::into_owned)
}

/// The text parsed as a single expression if it is one, and otherwise as statements, with the
/// mode that worked.  When neither works, the statements' error is the one reported, since a
/// pattern that is not an expression was most likely meant as statements.
pub(crate) fn parse_either(text: &str) -> Result<(Mode, Arena<'_>), ParseError> {
    parse_as(text, Mode::Expression)
        .map(|arena| (Mode::Expression, arena))
        .or_else(|_| parse_as(text, Mode::Module).map(|arena| (Mode::Module, arena)))
}

pub(crate) fn parse_as(text: &str, mode: Mode) -> Result<Arena<'_>, ParseError> {
    parse_from(Builder::new(PYTHON, text), text, mode)
}

/// The kinds whose text is a string's literal text, whatever their range.  Ruff makes an
/// f-string's literal parts, and so a format spec's, nodes of their own, so a placeholder that
/// is a whole literal part - `f"$x"`, `f"{a:$w}"` - is spanned by one; it is still literal.
const LITERAL_TEXT: &[&str] = &[
    "InterpolatedStringLiteralElement",
    "StringLiteral",
    "BytesLiteral",
];

/// The kinds that only gather a list, and that can stand without brackets of their own, so that
/// with one member the list and the member have the same range.  The member is the hole: one
/// hole is one item, as it is in every list that has brackets, and a sequence hole takes the
/// items.  A lambda's parameters are the one such list.
const BARE_LIST: &[&str] = &["Parameters"];

/// The hole a placeholder spanning `range` is: the outermost node below the root whose range is
/// exactly `range`, passing over a list that only gathers it ([`BARE_LIST`]), unless one of
/// those nodes is a string's literal text, in which case it is no hole at all.  The root never
/// is the hole: a pattern that is one placeholder parses to a root spanning just that, and its
/// content, not the root, is the hole.
pub(crate) fn node_spanning(arena: &Arena<'_>, range: &Range<usize>) -> Option<NodeId> {
    let mut spanning = arena
        .nodes()
        .skip(1)
        .filter(|&node| arena.range(node) == *range)
        .filter(|&node| !BARE_LIST.contains(&arena.kind(node).name()))
        .peekable();
    let outermost = *spanning.peek()?;
    spanning
        .all(|node| !LITERAL_TEXT.contains(&arena.kind(node).name()))
        .then_some(outermost)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each hole as its name (or `_`), `...` if a sequence, and the kind and text of its node.
    fn holes(pattern: &Pattern) -> Vec<String> {
        let arena = pattern.arena();
        pattern
            .holes()
            .map(|(node, hole)| {
                format!(
                    "{}{} {} {:?}",
                    hole.name.as_deref().unwrap_or("_"),
                    if hole.sequence { "..." } else { "" },
                    arena.kind(node),
                    arena.source(node)
                )
            })
            .collect()
    }

    fn compiled(text: &str) -> Pattern {
        compile_pattern(text).unwrap_or_else(|err| panic!("{text:?}: {err}"))
    }

    #[test]
    fn each_kind_of_hole_is_claimed_as_written() {
        let pattern = compiled("f($a, $_, $rest...)");
        let found = holes(&pattern);
        assert_eq!(found.len(), 3, "{found:?}");
        assert!(found[0].starts_with("a ExprName"), "{found:?}");
        assert!(found[1].starts_with("_ ExprName"), "{found:?}");
        assert!(found[2].starts_with("rest... ExprName"), "{found:?}");
        let unbound = compiled("g($...)");
        assert!(holes(&unbound)[0].starts_with("_... ExprName"));
    }

    #[test]
    fn an_expression_is_parsed_as_one_and_statements_as_statements() {
        let call = compiled("handle_request($a, $b)");
        assert_eq!(
            call.arena().kind(call.arena().root()).name(),
            "ModExpression"
        );
        let def = compiled("def $f($args...):\n    $body...\n");
        assert_eq!(def.arena().kind(def.arena().root()).name(), "ModModule");
        let found = holes(&def);
        assert!(found[0].starts_with("f Identifier"), "{found:?}");
        assert!(
            found[1].starts_with("args... ParameterWithDefault"),
            "{found:?}"
        );
        // At statement level the hole is the whole statement, the outermost node there.
        assert!(found[2].starts_with("body... StmtExpr"), "{found:?}");
    }

    #[test]
    fn a_hole_in_a_string_or_a_comment_is_literal_text() {
        for text in [
            "f(\"$x\")",
            "f('''$doc''')",
            "f(b\"$x\")",
            "f(r'$x')",
            "f(f\"cost $x\")",
            "f(f\"$x\")",
            "f(f\"$x{y}\")",
            "f(f\"{y}$x\")",
            "f(f\"{a:$w}\")",
            "f(t\"$x\")",
            "f(x)  # $x",
        ] {
            let pattern = compiled(text);
            assert_eq!(holes(&pattern), Vec::<String>::new(), "{text:?}");
            // Restored as written, so the pattern matches that text.
            assert_eq!(pattern.arena().text(), text);
        }
    }

    #[test]
    fn a_hole_joined_to_the_name_beside_it_is_not_python() {
        // The placeholder merges with the name before it, so no node spans it; it is put back as
        // written, and `x$a` is not Python.
        for text in ["f(x$a)", "f($a$b)"] {
            assert!(
                matches!(compile_pattern(text), Err(PatternError::Invalid { .. })),
                "{text:?}"
            );
        }
    }

    #[test]
    fn a_hole_in_an_f_string_field_is_a_hole() {
        let pattern = compiled("f\"value is {$x}\"");
        assert_eq!(holes(&pattern).len(), 1);
        assert!(holes(&pattern)[0].starts_with("x ExprName"));
        let mixed = compiled("f\"{$x} costs $y\"");
        let found = holes(&mixed);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(mixed.arena().text().contains("costs $y"));
    }

    #[test]
    fn a_brace_or_a_bare_sigil_is_never_claimed() {
        assert_eq!(claim("echo ${HOME} $ $1 $"), Vec::<Claim>::new());
        let pattern = compiled("f(\"${HOME}\", $a)");
        assert_eq!(holes(&pattern).len(), 1);
        assert!(pattern.arena().text().starts_with("f(\"${HOME}\""));
    }

    #[test]
    fn names_are_ascii_whatever_python_allows() {
        // A hole is quaff's, so its name is ASCII though Python's identifiers need not be.
        let claims = claim("$a1 $_x $é $9 $a² $e\u{301}");
        let names: Vec<_> = claims.iter().map(|c| c.hole.name.clone()).collect();
        assert_eq!(
            names,
            [
                Some("a1".into()),
                Some("_x".into()),
                Some("a".into()),
                Some("e".into())
            ]
        );
    }

    #[test]
    fn a_name_outside_ascii_in_code_is_refused_as_what_it_is() {
        for (text, spelled, offset) in [
            ("f($é)", "$é", 2),
            ("f(x, $aé)", "$aé", 5),
            ("f($e\u{301})", "$e\u{301}", 2),
            ("f($~é)", "$~é", 2),
            ("f($~aé)", "$~aé", 2),
        ] {
            let err = compile_pattern(text).unwrap_err();
            assert_eq!(
                err,
                PatternError::NonAsciiName {
                    spelled: spelled.into(),
                    offset
                },
                "{text:?}"
            );
            assert_eq!(err.offset(), Some(offset));
            assert!(
                err.to_string()
                    .ends_with("is not a hole: a hole's name is ASCII letters, digits and \"_\", not starting with a digit, whatever language the code is in"),
                "{err}"
            );
        }
        // In a string it is literal text, as any `$` there is.
        assert_eq!(holes(&compiled("f(\"$é\")")), Vec::<String>::new());
        // A `$` before what is no name at all is still only not Python.
        assert!(matches!(
            compile_pattern("f($9)"),
            Err(PatternError::Invalid { .. })
        ));
        assert_eq!(non_ascii_name("$² x"), 0);
        assert_eq!(non_ascii_name("${é}"), "${é}".len());
    }

    #[test]
    fn an_unbound_named_sequence_is_refused_pointing_to_the_one_spelling() {
        let err = compile_pattern("f(a, $_...)").unwrap_err();
        assert_eq!(
            err,
            PatternError::UnboundNamedSequence {
                offset: 5,
                may_be_empty: false
            }
        );
        assert_eq!(err.offset(), Some(5));
        assert_eq!(
            err.to_string(),
            "\"$_...\" is not a hole: a sequence that binds nothing is written \"$...\""
        );
    }

    #[test]
    fn one_name_as_both_a_node_and_a_sequence_is_refused() {
        let err = compile_pattern("f($x, g($x...))").unwrap_err();
        assert_eq!(
            err,
            PatternError::MixedHole {
                name: "x".into(),
                offset: 8,
                sequence: true
            }
        );
        assert!(
            err.to_string()
                .starts_with("\"$x\" is used for one node and, here, for a sequence")
        );
        // The other order names the use at the offset.
        let err = compile_pattern("f($x..., $x)").unwrap_err();
        assert_eq!(err.offset(), Some(9));
        assert_eq!(
            err.to_string(),
            "\"$x\" is used for a sequence and, here, for one node: a name is one or the other, \
             so give the sequence a name of its own"
        );
        assert!(compile_pattern("f($x, $x)").is_ok());
        assert!(compile_pattern("f($x..., g($x...))").is_ok());
        assert!(compile_pattern("f($_, $...)").is_ok());
    }

    #[test]
    fn a_sequence_at_the_edge_of_statements_names_the_side_to_bound_it_on() {
        let err = compile_pattern("$pre...\nx()\n").unwrap_err();
        assert_eq!(err.offset(), Some(0));
        assert!(
            err.to_string()
                .starts_with("\"$pre...\" starts the pattern's statements"),
            "{err}"
        );
        assert!(
            err.to_string().contains("put a statement before it"),
            "{err}"
        );
        let err = compile_pattern("x()\n$...\n").unwrap_err();
        assert_eq!(err.offset(), Some(4));
        assert!(
            err.to_string()
                .starts_with("\"$...\" ends the pattern's statements"),
            "{err}"
        );
        assert!(
            err.to_string().contains("put a statement after it"),
            "{err}"
        );
    }

    #[test]
    fn a_pattern_of_nothing_but_holes_is_refused() {
        for text in ["$x", "$_", "$x...", "$...", "$a\n$b\n"] {
            assert_eq!(
                compile_pattern(text).unwrap_err(),
                PatternError::NoShape,
                "{text:?}"
            );
        }
        assert!(
            PatternError::NoShape
                .to_string()
                .starts_with("the pattern is only holes")
        );
        assert_eq!(PatternError::NoShape.offset(), None);
        assert!(compile_pattern("$a\nx = 1\n").is_ok());
        assert!(compile_pattern("$a + 1").is_ok());
    }

    #[test]
    fn a_pattern_with_no_code_says_so_rather_than_blaming_holes() {
        for text in ["", "   ", "# $x", "\n# only a comment\n"] {
            assert_eq!(
                compile_pattern(text).unwrap_err(),
                PatternError::Empty,
                "{text:?}"
            );
        }
        assert_eq!(
            PatternError::Empty.to_string(),
            "the pattern has no code in it, only whitespace or comments"
        );
    }

    #[test]
    fn an_invalid_pattern_names_its_place_in_the_pattern_as_written() {
        // The error is after two holes, whose placeholders are longer than `$a` and `$b`.
        let err = compile_pattern("f($a, $b))").unwrap_err();
        let PatternError::Invalid { offset, message } = &err else {
            panic!("{err:?}");
        };
        assert_eq!(*offset, 9, "{message}");
        assert_eq!(err.offset(), Some(9));
        assert_eq!(
            err.to_string(),
            format!("the pattern is not Python: {message}")
        );
        // An error inside a placeholder points at the start of the hole.
        let sub = substitute("$abc", &claim("$abc"), |_| true, &[], "__h");
        assert_eq!(sub.written_offset(2), 0);
        assert_eq!(sub.written_offset(sub.text.len()), 4);
    }

    #[test]
    fn a_placeholder_never_collides_with_a_name_in_the_pattern() {
        let pattern = compiled("__quaff_hole0($a)");
        let found = holes(&pattern);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].starts_with("a ExprName"), "{found:?}");
        assert_eq!(placeholder_stem("x __quaff_hole y"), "__quaff_hole_");
    }

    #[test]
    fn text_too_long_is_its_own_error() {
        let err = invalid(
            ParseError::TooLong(quaffed_syntax::TooLong { len: 9 }),
            &substitute("", &[], |_| true, &[], "__h"),
        );
        assert!(matches!(err, PatternError::TooLong(_)));
        assert!(err.to_string().starts_with("the text is 9 bytes"));
    }
}
