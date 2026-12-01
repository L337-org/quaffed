// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Gavin Lucas

//! A structural `replace` in one file's text: each match written over with its rewrite.
//!
//! The language is reached only through its [`FrontEnd`]: what the arena does not say of
//! statements, lists and layout - its separators, how a line continues, which lists may lose an
//! item - is its [`Editing`], and no kind is named here.  The examples below are Python's.
//!
//! A rewrite is built from two sources only.  A hole writes back the source its name captured,
//! with the brackets that only wrap it; everything else comes from the template, exactly as
//! written.  What is derived rather than written: the indentation of a template's later lines and
//! of captured statements moved to another depth, the file's own line ending for the template's
//! line breaks, and the layout a pattern ignores - trailing commas, comments, and line breaks
//! inside brackets, which survive the edit or refuse it.  A match inside another's hole is
//! rewritten first, in levels; matches that overlap otherwise are refused.  A value written into
//! a string is escaped so that the string holds it as text, and questioned; one the literal
//! cannot hold is refused.  A refused edit changes nothing in the file.
//!
//! A capture written where the language reads it together with what surrounds it - `x + 1` into
//! `$a * 2` - is refused: the code would mean something other than the template says, and adding
//! brackets would write something other than the template, so the message shows where brackets
//! round the hole make the template mean what it says.
//!
//! Statements written where the code around them shares their line - after a semicolon, or in a
//! block on its header's line - are given lines of their own where they need them, as
//! [`lines`] lays them out, so that each stays in the block it was in; an outcome that leaves one
//! in another block is refused.  So is an edit that leaves code outside the construct it needs,
//! as [`FrontEnd::misplaced`] finds it - in Python, a `return`, `yield`, `await`, `break` or
//! `continue` - which the language parses but cannot compile.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use quaffed_syntax::{
    Arena, Bracket, Captured, Editing, FrontEnd, Kind, Lexed, Misplaced, NodeId, ParseError,
    Pattern, Rewrite, find_captured, find_where_captured,
};

use crate::search::{Match, Position};

mod layout;
mod lines;

use crate::structural::{Found, Unparsed, Where, last_char, positions, unparsed};
use layout::{After, Before, WrittenSite};
use lines::{LEFT_BLOCK, Needs, Placed, Slot};

/// What replacing a pattern in one file found and did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Replaced {
    /// Every match, in source order, as a search reports it.
    pub found: Vec<Found>,
    /// The file's new text, `None` if nothing matched; or why the edit is refused.
    pub outcome: Result<Option<Edited>, Refused>,
}

/// A file's text once every match is rewritten, and what in it may not mean what was meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edited {
    /// The new text.
    pub text: String,
    /// For each stretch of the text as it was that the rewrite wrote over, in order, where it was
    /// and where what was written over it stands in [`Edited::text`].  A match nested in another
    /// is inside the other's stretch.  Taken as a claim, to be checked, not as certain.
    pub over: Vec<(Range<usize>, Range<usize>)>,
    /// Each place a value was escaped to stay text in the string the rewrite writes it into:
    /// written as asked, but questioned, in case the code was meant to run.
    pub questioned: Vec<Questioned>,
}

/// A place an edit was made as written but may not mean what was meant, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Questioned {
    /// Where in the file as it was.
    pub at: Position,
    /// Why, and what to change if it is not what was meant.
    pub why: String,
}

/// Why an edit to a file is refused: where, and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// Where in the file.
    pub at: Position,
    /// Why, and what to change.
    pub why: String,
}

/// What an unnamed hole is called once [`name_every_hole`] names it: `#` cannot start a name a
/// script spells, so it cannot meet one.
const UNNAMED: &str = "#";

/// `pattern` with each unnamed hole, `$_` or `$...`, given a name of its own that no script can
/// spell, so that what it matched is captured as a named hole's is.  A rewrite cannot write it
/// back, but it still needs to know where it was: a bracket inside what `$_` matched is the
/// hole's, dropped with it, not one the pattern spelled.  Each name is used once, so it compares
/// nothing and matches exactly what the unnamed hole did.
#[must_use]
pub fn name_every_hole(pattern: &Pattern) -> Pattern {
    pattern.renamed(|i, hole| Some(hole.name.clone().unwrap_or_else(|| format!("{UNNAMED}{i}"))))
}

/// Every match of `pattern` in `text`, a file's decoded text in `language`, kept by `filter`
/// where there is one, each written over with `rewrite`.
///
/// # Errors
///
/// Returns [`Unparsed`] if the text does not parse in its language; nothing is searched or
/// replaced in it.
pub fn replace(
    language: &dyn FrontEnd,
    text: &str,
    pattern: &Pattern,
    filter: Option<&Where>,
    rewrite: &Rewrite,
) -> Result<Replaced, Unparsed> {
    let arena = language.parse(text).map_err(|err| unparsed(text, err))?;
    // Every name the pattern binds is captured, not only those the rewrite writes: what a hole
    // matched is the hole's, written back or dropped as the rewrite says, and only what stands
    // outside every hole is the pattern's own.  An unnamed hole is captured only once
    // [`name_every_hole`] has named it.
    let mut names: Vec<&str> = Vec::new();
    let pattern_names = pattern.holes().filter_map(|(_, hole)| hole.name.as_deref());
    for name in rewrite
        .sites()
        .iter()
        .map(|site| site.name.as_str())
        .chain(pattern_names)
    {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let captured = match filter {
        None => find_captured(pattern, &arena, &names),
        Some(filter) => find_where_captured(
            pattern,
            &arena,
            &filter.names,
            &mut |nodes| (filter.holds)(&arena, nodes),
            &names,
        ),
    };
    let wanted: Vec<usize> = captured
        .iter()
        .flat_map(|m| [m.range.start, last_char(text, &m.range)])
        .collect();
    let placed = positions(text, &wanted);
    let found = captured
        .iter()
        .map(|m| Found {
            at: Match {
                start: placed[&m.range.start],
                end: placed[&last_char(text, &m.range)],
            },
            range: m.range.clone(),
        })
        .collect();
    let outcome = if captured.is_empty() {
        Ok(None)
    } else {
        nested(language, text, &arena, &captured, &names, rewrite).map(Some)
    };
    Ok(Replaced { found, outcome })
}

/// `text`, parsed as `arena`, with every match in `captured` written over, each capture in the
/// order of `names`.  A match inside what another's hole captured is rewritten first, so that
/// the hole writes back the rewritten code: the matches are rewritten in levels, the most deeply
/// nested first, each level an ordinary rewrite of the text the one before left.  Matches that
/// overlap without one standing inside the other's capture cannot both be rewritten, and refuse
/// the edit.  Every place a refusal or a question names is where it was in `text`.
fn nested(
    language: &dyn FrontEnd,
    text: &str,
    arena: &Arena<'_>,
    captured: &[Captured],
    names: &[&str],
    rewrite: &Rewrite,
) -> Result<Edited, Refused> {
    let at = |offset: usize| positions(text, &[offset])[&offset];
    // Lexed once for the first level, which widening the captures reads too.
    let first_lexed = language.lex(text);
    let captured = &whole_brackets(language, text, arena, &first_lexed, captured);
    let captured = &leading_comments(text, arena, &first_lexed, captured);
    let depths = depths(captured).map_err(|(later, earlier)| {
        let earlier = at(captured[earlier].range.start);
        Refused {
            at: at(captured[later].range.start),
            why: format!(
                "this match overlaps the one at line {}, column {}, though it stands in none of \
                 that one's holes, so rewriting one would change or remove the other: narrow the \
                 pattern so that its matches cannot overlap",
                earlier.line, earlier.column
            ),
        }
    })?;
    let deepest = depths.iter().copied().max().unwrap_or(0);
    let mut current = text.to_owned();
    let mut maps: Vec<Vec<(Range<usize>, Range<usize>)>> = Vec::new();
    let mut questioned = Vec::new();
    for depth in (0..=deepest).rev() {
        let level: Vec<Captured> = captured
            .iter()
            .zip(&depths)
            .filter(|(_, d)| **d == depth)
            .map(|(found, _)| moved_match(&maps, found))
            .collect::<Vec<_>>();
        let mut level = level;
        level.sort_by_key(|found| found.range.start);
        let parsed;
        let level_arena = if maps.is_empty() {
            arena
        } else {
            match language.parse(&current) {
                Ok(arena) => {
                    parsed = arena;
                    &parsed
                }
                Err(err) => {
                    // Named where the parse failed, mapped back to the file as it was, since the
                    // text between levels is never seen.
                    let (offset, message) = match err {
                        ParseError::Invalid { message, offset } => (offset, message),
                        ParseError::TooLong(err) => (level[0].range.start, err.to_string()),
                    };
                    return Err(Refused {
                        at: at(backward(&maps, offset)),
                        why: format!(
                            "once the matches inside another match here are rewritten, the code \
                             no longer parses, so the outer one cannot be rewritten round them: \
                             {message}"
                        ),
                    });
                }
            }
        };
        let later_lexed;
        let level_lexed = if maps.is_empty() {
            &first_lexed
        } else {
            later_lexed = language.lex(&current);
            &later_lexed
        };
        let done = rewritten(
            language,
            &current,
            level_arena,
            level_lexed,
            &level,
            names,
            rewrite,
        )
        .map_err(|(offset, why)| Refused {
            at: at(backward(&maps, offset)),
            why,
        })?;
        questioned.extend(done.questioned.into_iter().map(|(offset, why)| Questioned {
            at: at(backward(&maps, offset)),
            why,
        }));
        maps.push(done.edits);
        current = done.text;
    }
    questioned.sort_by_key(|q| (q.at.line, q.at.column));
    let over = outermost_over(&maps);
    if let Some((offset, why)) = left_outside(language, text, &current, &over) {
        return Err(Refused {
            at: at(offset),
            why,
        });
    }
    Ok(Edited {
        text: current,
        over,
        questioned,
    })
}

/// What the levels in `maps` wrote over in the text as it was.  The outermost level's matches
/// hold every deeper one, so its stretches are all that changed, each mapped back through the
/// levels before it.
fn outermost_over(maps: &[Vec<(Range<usize>, Range<usize>)>]) -> Vec<(Range<usize>, Range<usize>)> {
    let (last, before) = maps.split_last().expect("a match makes at least one level");
    last.iter()
        .map(|(old, new)| {
            (
                backward(before, old.start)..backward(before, old.end),
                new.clone(),
            )
        })
        .collect()
}

/// Why an edit of `old` into `new` is refused for the first statement or expression it leaves
/// outside the construct it needs - a `return` outside a function, a `break` outside a loop -
/// with where the match that wrote it starts in `old`; or `None`.  Each parses anywhere, so
/// neither the parse check nor the matcher sees it.  Only what the edit wrote, the new side of
/// each of `over`, is judged, and only beyond as many of the same kind as stood outside in what
/// it wrote over: one already misplaced and carried through a hole is the file's, not the
/// edit's.  A new text that does not parse is left to the parse check.
fn left_outside(
    language: &dyn FrontEnd,
    old: &str,
    new: &str,
    over: &[(Range<usize>, Range<usize>)],
) -> Option<(usize, String)> {
    let words = language.editing().misplaceable;
    if !over
        .iter()
        .any(|(_, written)| words.iter().any(|k| new[written.clone()].contains(k)))
    {
        return None;
    }
    // Each found in a stretch the edit wrote over, on its new side or its old, with where that
    // stretch starts in `old`.
    let inside = |found: Vec<Misplaced>, new_side: bool| {
        found
            .into_iter()
            .filter_map(|m| {
                over.iter()
                    .find(|(was, now)| if new_side { now } else { was }.contains(&m.offset))
                    .map(|(was, _)| (was.start, m))
            })
            .collect::<Vec<_>>()
    };
    let now = inside(language.misplaced(new).ok()?, true);
    if now.is_empty() {
        return None;
    }
    let was = inside(language.misplaced(old).ok()?, false);
    let count = |found: &[(usize, Misplaced)], what: &str| {
        found.iter().filter(|(_, m)| m.what == what).count()
    };
    let (offset, Misplaced { what, needs, .. }) = now
        .iter()
        .find(|(_, m)| count(&now, m.what) > count(&was, m.what))?;
    let name = language.language().name();
    Some((
        *offset,
        format!(
            "the rewrite would leave `{what}` outside {needs}, which {name} parses but refuses \
             to run, so the file would no longer compile: keep `{what}` inside {needs} in the \
             rewrite, or narrow the pattern so that it does not match here"
        ),
    ))
}

/// `captured` with each capture widened to the whole of the code it stands for.  A node's range
/// leaves out the brackets that only wrap it, which the matcher ignores, so `$y` over
/// `(a +\n b)` would capture `a +\n b` and write it back without them, and a sequence hole,
/// from its first node's start to its last's end, would cut such brackets in half.  So each
/// capture takes in any bracket it holds one end of, and then any brackets that wrap it with
/// nothing but layout between: what the pattern ignored survives with what it wraps.  A bracket
/// some node spans - a call's arguments, a tuple, a list - is that node's, never only a
/// wrapping.
fn whole_brackets(
    language: &dyn FrontEnd,
    text: &str,
    arena: &Arena<'_>,
    lexed: &Lexed,
    captured: &[Captured],
) -> Vec<Captured> {
    let wrapping = Wrapping::new(text, arena, lexed, language.editing().grouping_bracket);
    captured
        .iter()
        .map(|found| Captured {
            range: found.range.clone(),
            captures: found
                .captures
                .iter()
                .map(|capture| wrapping.widened(&found.range, capture))
                .collect(),
            left_out: found.left_out.clone(),
        })
        .collect()
}

/// `captured` with each capture that starts at a block's first statement widened back over the
/// comments on lines of their own before it, within its match: such a comment is the block's, as
/// a reader of the pattern would point at it with the statements, so a hole for them takes it
/// and writes it back.  A comment on the header's own line is the header's, and is carried to
/// the line the rewrite writes before the block instead ([`Header::carry`]).
fn leading_comments(
    text: &str,
    arena: &Arena<'_>,
    lexed: &Lexed,
    captured: &[Captured],
) -> Vec<Captured> {
    let firsts = block_starts(arena);
    let line_start = |at: usize| text[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    // The comment that is all of the line before the one `at` starts, if it is one.
    let own_line_before = |at: usize| -> Option<usize> {
        let line = line_start(at);
        let previous = line.checked_sub(1)?;
        let previous = if text[..previous].ends_with('\r') && text[previous..].starts_with('\n') {
            previous - 1
        } else {
            previous
        };
        let start = line_start(previous);
        let content = text[start..previous].trim_start();
        if content.is_empty() {
            // A blank line: what stands above it decides, so the search goes on from it.
            return Some(start);
        }
        let comment = previous - content.len();
        lexed
            .comments
            .iter()
            .any(|c| c.start == comment && c.end == previous)
            .then_some(comment)
    };
    let widened = |found: &Captured, capture: &Range<usize>| -> Range<usize> {
        if capture.is_empty() || !firsts.contains(&capture.start) {
            return capture.clone();
        }
        let mut start = capture.start;
        let mut at = capture.start;
        while let Some(above) = own_line_before(at) {
            if above < found.range.start || above == at {
                break;
            }
            if lexed.comments.iter().any(|c| c.start == above) {
                start = above;
            }
            at = above;
        }
        start..capture.end
    };
    captured
        .iter()
        .map(|found| Captured {
            range: found.range.clone(),
            captures: found
                .captures
                .iter()
                .map(|capture| widened(found, capture))
                .collect(),
            left_out: found.left_out.clone(),
        })
        .collect()
}

/// Where each block's first statement starts: a statement whose sibling before it, if any, is no
/// statement of the same list.
fn block_starts(arena: &Arena<'_>) -> HashSet<usize> {
    let mut firsts = HashSet::new();
    for node in arena.nodes() {
        let mut before: Option<NodeId> = None;
        for child in arena.children(node) {
            if let Some(list) = arena.list(child)
                && before.is_none_or(|before| arena.list(before) != Some(list))
            {
                firsts.insert(arena.range(child).start);
            }
            before = Some(child);
        }
    }
    firsts
}

/// `range` of `text`, lexed as `lexed`, less the comments and whitespace it starts with.
fn past_comments(text: &str, lexed: &Lexed, range: &Range<usize>) -> Range<usize> {
    let mut start = range.start;
    loop {
        let rest = &text[start..range.end];
        let skipped = start + (rest.len() - rest.trim_start().len());
        match lexed
            .comments
            .iter()
            .find(|comment| comment.start == skipped)
        {
            Some(comment) if comment.end < range.end => start = comment.end,
            _ => return skipped..range.end,
        }
    }
}

/// What widens a stretch of code to the whole of what it stands for: the brackets it holds one
/// end of, and those that only wrap it.
struct Wrapping<'a> {
    text: &'a str,
    lexed: &'a Lexed,
    /// The language's bracket that only groups: no other wraps code.
    grouping: char,
    /// Every node's range, as `(start, end)`: a bracket some node spans is that node's.
    nodes: HashSet<(usize, usize)>,
    /// For each bracket, by its place in `lexed.brackets`, the one it stands directly inside.
    outer: Vec<Option<usize>>,
}

impl<'a> Wrapping<'a> {
    fn new(text: &'a str, arena: &Arena<'_>, lexed: &'a Lexed, grouping: char) -> Self {
        let nodes = arena
            .nodes()
            .map(|node| {
                let range = arena.range(node);
                (range.start, range.end)
            })
            .collect();
        // Brackets nest, and are in the order they open, so the one each stands inside is the
        // nearest before it still open.
        let mut outer = Vec::with_capacity(lexed.brackets.len());
        let mut open: Vec<usize> = Vec::new();
        for (index, bracket) in lexed.brackets.iter().enumerate() {
            while open
                .last()
                .is_some_and(|&last| lexed.brackets[last].close < bracket.open)
            {
                open.pop();
            }
            outer.push(open.last().copied());
            open.push(index);
        }
        Wrapping {
            text,
            lexed,
            grouping,
            nodes,
            outer,
        }
    }

    /// The brackets that hold `at`, from either end inclusive, innermost first: found from the
    /// last to open at or before it, through the brackets each stands inside, so that only
    /// those around `at` are looked at.
    fn around(&self, at: usize) -> impl Iterator<Item = &Bracket> {
        let brackets = &self.lexed.brackets;
        let last = brackets.partition_point(|b| b.open <= at).checked_sub(1);
        std::iter::successors(last, |&index| self.outer[index])
            .map(|index| &brackets[index])
            .filter(move |b| at <= b.close)
    }

    /// Whether the first code or comment after `at` on its line is a comment.
    fn comment_after(&self, at: usize) -> bool {
        let rest = &self.text[at..line_end(self.text, at)];
        self.comment_at(at + rest.len() - rest.trim_start().len())
    }

    /// Whether a comment starts at `at`.
    fn comment_at(&self, at: usize) -> bool {
        self.lexed
            .comments
            .binary_search_by_key(&at, |comment| comment.start)
            .is_ok()
    }

    /// Whether `range` holds only whitespace and comments.
    fn layout(&self, range: Range<usize>) -> bool {
        let mut at = range.start;
        loop {
            let rest = &self.text[at..range.end];
            at += rest.len() - rest.trim_start().len();
            let comments = &self.lexed.comments;
            let index = comments.partition_point(|c| c.start < at);
            match comments
                .get(index)
                .filter(|c| c.start == at && c.end <= range.end)
            {
                Some(comment) => at = comment.end,
                None => return at == range.end,
            }
        }
    }

    /// `capture` taking in any bracket inside `within` it holds one end of, and then any that
    /// wrap it with nothing but layout between.
    fn widened(&self, within: &Range<usize>, capture: &Range<usize>) -> Range<usize> {
        let mut capture = capture.clone();
        if capture.is_empty() {
            return capture;
        }
        let wrapping = |b: &&Bracket| {
            self.text[b.open..].starts_with(self.grouping)
                && !self.nodes.contains(&(b.open, b.close + 1))
        };
        loop {
            let inside = |b: &Bracket| within.start <= b.open && b.close < within.end;
            // A bracket with one end in the capture, or wrapping it, holds its first or its last
            // byte, so only the brackets around those two are looked at, in the order they open.
            let mut near: Vec<&Bracket> = self
                .around(capture.start)
                .chain(self.around(capture.end - 1))
                .collect();
            near.sort_unstable_by_key(|b| b.open);
            near.dedup_by_key(|b| b.open);
            let cut = near
                .iter()
                .copied()
                .find(|b| inside(b) && capture.contains(&b.open) != capture.contains(&b.close));
            let wraps = near.iter().copied().filter(wrapping).find(|b| {
                inside(b)
                    && b.open < capture.start
                    && capture.end <= b.close
                    && self.layout(b.open + 1..capture.start)
                    && self.layout(capture.end..b.close)
            });
            match cut.or(wraps) {
                Some(b) => capture = capture.start.min(b.open)..capture.end.max(b.close + 1),
                None => return capture,
            }
        }
    }
}

/// How deeply each match stands inside the others' captures, or the two matches, later and
/// earlier, that overlap without one standing inside a capture of the other.
fn depths(captured: &[Captured]) -> Result<Vec<usize>, (usize, usize)> {
    let mut depths = vec![0; captured.len()];
    // Outermost first where matches start together, as `f(x)` and `f(x).g()` can.
    let mut order: Vec<usize> = (0..captured.len()).collect();
    order.sort_by_key(|&i| {
        (
            captured[i].range.start,
            std::cmp::Reverse(captured[i].range.end),
        )
    });
    // The matches still open where each one starts, outermost first.
    let mut open: Vec<usize> = Vec::new();
    for j in order {
        let found = &captured[j];
        while open
            .last()
            .is_some_and(|&i| captured[i].range.end <= found.range.start)
        {
            open.pop();
        }
        if let Some(&i) = open.last() {
            let held = captured[i]
                .captures
                .iter()
                .any(|c| c.start <= found.range.start && found.range.end <= c.end);
            if !held {
                return Err((j, i));
            }
            depths[j] = open.len();
        }
        open.push(j);
    }
    Ok(depths)
}

/// `found`, a match in the text before `maps`, with every place it names moved by [`forward`]
/// through them.
fn moved_match(maps: &[Vec<(Range<usize>, Range<usize>)>], found: &Captured) -> Captured {
    Captured {
        range: forward(maps, found.range.start)..forward(maps, found.range.end),
        captures: forwarded(maps, &found.captures),
        left_out: found
            .left_out
            .iter()
            .map(|ranges| forwarded(maps, ranges))
            .collect(),
    }
}

/// Each of `ranges` moved by [`forward`] through `maps`, end and start alike.
fn forwarded(
    maps: &[Vec<(Range<usize>, Range<usize>)>],
    ranges: &[Range<usize>],
) -> Vec<Range<usize>> {
    ranges
        .iter()
        .map(|range| forward(maps, range.start)..forward(maps, range.end))
        .collect()
}

/// Where `offset` of the text before the levels in `maps` stands after them.  Each level maps
/// what it rewrote, an old range, to what it wrote, a new one; an offset at or after an old
/// range's end moves with the text after it.
fn forward(maps: &[Vec<(Range<usize>, Range<usize>)>], offset: usize) -> usize {
    maps.iter().fold(offset, |offset, level| {
        let mut moved = offset;
        for (old, new) in level {
            if old.end <= offset {
                moved = moved + new.len() - old.len();
            }
        }
        moved
    })
}

/// Where `offset` of the text after the levels in `maps` stood before them: inside what a level
/// wrote, where that match started.
fn backward(maps: &[Vec<(Range<usize>, Range<usize>)>], offset: usize) -> usize {
    maps.iter().rev().fold(offset, |offset, level| {
        let mut moved = offset;
        for (old, new) in level {
            if new.start <= offset && offset < new.end {
                return old.start;
            }
            if new.end <= offset {
                moved = moved + old.len() - new.len();
            }
        }
        moved
    })
}

/// One level's rewrite: the new text; each match's old range in the text it was given and the
/// range it was written to in the new; and what was questioned, at offsets of the old text.
struct Level {
    text: String,
    edits: Vec<(Range<usize>, Range<usize>)>,
    questioned: Vec<(usize, String)>,
}

/// `text`, parsed as `arena`, with every match in `captured`, none overlapping, written over,
/// each capture in the order of `names`; or why not, at an offset of `text`.
fn rewritten(
    language: &dyn FrontEnd,
    text: &str,
    arena: &Arena<'_>,
    lexed: &Lexed,
    captured: &[Captured],
    names: &[&str],
    rewrite: &Rewrite,
) -> Result<Level, (usize, String)> {
    if !rewrite.has_code() {
        return deleted(language, text, arena, lexed, captured, names, rewrite);
    }
    let before = Before {
        language,
        text,
        arena,
        lexed,
        captured,
        names,
    };
    // A comment at the edge of one of the match's own brackets is carried with it, or refused,
    // once the rewrite is written; any other the rewrite does not write back is refused here.
    let edges = layout::edge_comments(&before);
    let Writing {
        out,
        written,
        written_sites,
        escapes,
        laid,
        slots,
    } = write_matches(&before, rewrite, &edges)?;
    let edits = |now: &[Range<usize>]| level_edits(captured, &written, now, &laid);
    // A file that no longer parses is left to the parse check, which refuses it.
    let Ok(out_arena) = language.parse(&out) else {
        return Ok(Level {
            edits: edits(&written),
            text: out,
            questioned: escapes,
        });
    };
    left_block(captured, &slots, &written, &edits(&written), &out_arena)?;
    let after = After {
        text: &out,
        arena: &out_arena,
        written: &written,
        sites: &written_sites,
    };
    let carried = layout::carry(&before, &after)?;
    let carried_arena;
    let (text, arena, sites, written) = if let Some(carried) = &carried {
        carried_arena = language
            .parse(&carried.text)
            .expect("layout is carried only where it parses");
        (
            carried.text.as_str(),
            &carried_arena,
            carried.sites.as_slice(),
            carried.written.as_slice(),
        )
    } else {
        (
            out.as_str(),
            &out_arena,
            written_sites.as_slice(),
            written.as_slice(),
        )
    };
    if let Some(refused) = regrouped(&before, (text, arena), sites, rewrite) {
        return Err(refused);
    }
    let edits = edits(written);
    Ok(Level {
        questioned: escapes,
        edits,
        text: carried.map_or(out, |carried| carried.text),
    })
}

/// The file once every match is written over, as [`write_matches`] writes it.
struct Writing {
    out: String,
    /// Where each match's rewrite was written in `out`.
    written: Vec<Range<usize>>,
    /// Where each code site in each rewrite was written in `out`.
    written_sites: Vec<WrittenSite>,
    /// Values escaped to stay text in a string, at their match's start, to be questioned.
    escapes: Vec<(usize, String)>,
    /// Where each change laid out round the matches was made: its old range and its new.
    laid: Vec<(Range<usize>, Range<usize>)>,
    /// Where each match shares its line with other code, as [`laid_out`] found.
    slots: Vec<Option<Slot>>,
}

/// The text of `before` with each match written over with its rendering of `rewrite`, and the
/// text round them laid out as [`laid_out`] decides; or why not, at an offset of the text.  A
/// comment in `edges`, at the edge of one of the match's own brackets, is carried with it once
/// the whole file is written; any other the rewrite does not write back is refused here.
fn write_matches(
    before: &Before<'_>,
    rewrite: &Rewrite,
    edges: &[Range<usize>],
) -> Result<Writing, (usize, String)> {
    let Before {
        language,
        text,
        arena,
        lexed,
        captured,
        names,
    } = *before;
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    // Where each match's rewrite, and each code site in it, was written in `out`: checked once
    // the whole file is written.
    let mut written: Vec<Range<usize>> = Vec::with_capacity(captured.len());
    let mut written_sites: Vec<WrittenSite> = Vec::new();
    // Values escaped to stay text in a string, at their match's start, to be questioned.
    let mut escapes: Vec<(usize, String)> = Vec::new();
    let Laid {
        slots,
        bases,
        changes,
    } = laid_out(before, rewrite)?;
    let mut changes = changes.into_iter().peekable();
    // Where each change to the text around the matches was made: its old range and its new.
    let mut laid: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    for (index, found) in captured.iter().enumerate() {
        let rendered = render(
            language,
            text,
            arena,
            found,
            names,
            rewrite,
            lexed,
            &bases[index],
        )
        .map_err(|why| (found.range.start, why))?;
        if let Some(comment) = dropped_comment(lexed, found, edges, &rendered, rewrite, names) {
            return Err((
                comment.start,
                format!(
                    "the comment {:?} is in the match but in no capture the rewrite writes back, \
                     so the edit would drop it: capture it with a sequence hole, such as \
                     $args..., or narrow the pattern so that it does not match here",
                    &text[comment.clone()]
                ),
            ));
        }
        for name in &rendered.escaped {
            escapes.push((found.range.start, escaped_note(text, found, names, name)));
        }
        copied = write_changes(
            text,
            &mut out,
            copied,
            &mut changes,
            found.range.start,
            &mut laid,
        );
        out.push_str(&text[copied..found.range.start]);
        let base = out.len();
        for (range, sequence, name, site) in rendered.code {
            written_sites.push(WrittenSite {
                range: base + range.start..base + range.end,
                found: index,
                sequence,
                name,
                site,
            });
        }
        out.push_str(&rendered.text);
        written.push(base..out.len());
        copied = found.range.end;
    }
    copied = write_changes(text, &mut out, copied, &mut changes, text.len(), &mut laid);
    out.push_str(&text[copied..]);
    Ok(Writing {
        out,
        written,
        written_sites,
        escapes,
        laid,
        slots,
    })
}

/// Writes onto `out` the text from `copied` up to each of `changes` that starts at or before
/// `until`, and the change's text in place of its range, recording its old range and its new in
/// `laid`; returns where copying the text resumes.  A change at a match's start, the empty gap
/// after a header's colon with no space after it, goes before the match.
fn write_changes(
    text: &str,
    out: &mut String,
    mut copied: usize,
    changes: &mut std::iter::Peekable<std::vec::IntoIter<(Range<usize>, String)>>,
    until: usize,
    laid: &mut Vec<(Range<usize>, Range<usize>)>,
) -> usize {
    while let Some((range, line)) = changes.next_if(|(range, _)| range.start <= until) {
        out.push_str(&text[copied..range.start]);
        laid.push((range.clone(), out.len()..out.len() + line.len()));
        out.push_str(&line);
        copied = range.end;
    }
    copied
}

/// A level's edits, in order: each match in `captured` written at `written`, now at `now` once
/// layout is carried, and each change in `laid` round them.  Carrying layout changes text only
/// inside what a match's rewrite wrote, so a change after a match moves as that match's end
/// does.
fn level_edits(
    captured: &[Captured],
    written: &[Range<usize>],
    now: &[Range<usize>],
    laid: &[(Range<usize>, Range<usize>)],
) -> Vec<(Range<usize>, Range<usize>)> {
    let shift = |at: usize| -> isize {
        written
            .iter()
            .zip(now)
            .take_while(|(old, _)| old.end <= at)
            .last()
            .map_or(0, |(old, new)| {
                new.end.cast_signed() - old.end.cast_signed()
            })
    };
    let mut all: Vec<(Range<usize>, Range<usize>)> = captured
        .iter()
        .zip(now)
        .map(|(found, new)| (found.range.clone(), new.clone()))
        .chain(laid.iter().map(|(old, new)| {
            let moved = |at: usize| {
                at.checked_add_signed(shift(new.start))
                    .expect("carrying layout never moves text before its start")
            };
            (old.clone(), moved(new.start)..moved(new.end))
        }))
        .collect();
    // An empty change at a match's start was written before it.
    all.sort_by_key(|(old, _)| (old.start, old.end));
    all
}

/// Each match's layout, as [`laid_out`] decides it: where it shares its line with other code,
/// and the indentation of the block it is in, and the changes to the text around the matches
/// that give their rewrites lines of their own, in order.
struct Laid {
    slots: Vec<Option<Slot>>,
    bases: Vec<String>,
    changes: Vec<(Range<usize>, String)>,
}

/// The layout of every match in `before`, decided before any is written, since laying out a
/// block on its header's line changes text before the first match in it; or why a match cannot
/// be laid out, at its start.  A match that shares its line is rendered once at no depth, so
/// that it parses alone, to see what it needs of the line.
fn laid_out(before: &Before<'_>, rewrite: &Rewrite) -> Result<Laid, (usize, String)> {
    let Before {
        language,
        text,
        arena,
        lexed,
        captured,
        names,
    } = *before;
    let template_unit = language.lex(rewrite.text()).indent_unit;
    let mut slots = Vec::with_capacity(captured.len());
    let mut bases = Vec::with_capacity(captured.len());
    let mut changes = Vec::new();
    for found in captured {
        let slot = Slot::find(text, arena, lexed, language.editing(), &found.range);
        let base = match &slot {
            None => line_indent(text, found.range.start),
            Some(slot) => {
                let alone = render(language, text, arena, found, names, rewrite, lexed, "")
                    .map_err(|why| (found.range.start, why))?;
                let ending = line_ending(text, found.range.start);
                let here = local_unit(text, lexed, &found.range);
                let unit = here.as_deref().or(template_unit.as_deref());
                let layout = slot
                    .lay_out(Needs::of_text(language, &alone.text), unit, ending)
                    .map_err(|why| (found.range.start, why.to_owned()))?;
                changes.extend(layout.changes);
                layout.indent
            }
        };
        slots.push(slot);
        bases.push(base);
    }
    Ok(Laid {
        slots,
        bases,
        changes: in_order(changes),
    })
}

/// The backstop for a layout nothing in [`lines`] foresaw: refuses, at the match's start, the
/// first match of `captured` with a slot whose rewrite, written at `written` in the new text
/// parsed as `arena`, leaves a statement it wrote at its top level, or one beside it on its
/// line, in a block other than the one the match stood in.  `edits` take an offset of the old
/// text to the new.  A statement beside it that another match rewrote is that match's to answer
/// for.
fn left_block(
    captured: &[Captured],
    slots: &[Option<Slot>],
    written: &[Range<usize>],
    edits: &[(Range<usize>, Range<usize>)],
    arena: &Arena<'_>,
) -> Result<(), (usize, String)> {
    let maps = [edits.to_vec()];
    let moved = |at: usize| forward(&maps, at);
    for ((found, slot), written) in captured.iter().zip(slots).zip(written) {
        let Some(slot) = slot else { continue };
        let beside = slot
            .beside
            .iter()
            .filter(|b| {
                !captured
                    .iter()
                    .any(|c| c.range.start < b.end && b.start < c.range.end)
            })
            .map(|b| moved(b.start))
            .collect();
        let placed = Placed {
            slot,
            written: written.clone(),
            beside,
        };
        if !placed.stays(arena, moved) {
            return Err((found.range.start, LEFT_BLOCK.to_owned()));
        }
    }
    Ok(())
}

/// `text`, parsed as `arena`, with every match in `captured`, none overlapping, deleted by a
/// rewrite with no code: each written over with the rewrite's comment, if it has one, or with
/// nothing.
///
/// A rewrite with no code leaves nothing to say where the code around a match goes, so the
/// match takes what would otherwise be left as debris: a statement or a list item alone on its
/// lines takes those lines whole, its trailing comment and line break with them, unless the
/// rewrite writes a comment there; otherwise the match takes one separator - a comma or a
/// semicolon - its parent holds next to it, the one after it unless that one is a trailing comma
/// and there is one before it.  A comma is taken across line breaks, since it separates the item
/// from its neighbour wherever they fall; a semicolon only from the match's own line.
/// Everything inside the match goes with it, comments included, since they describe code that
/// is gone.  A comment the rewrite writes may not have code after it on its line, which it would
/// swallow.  A result that does not parse is left to the parse check, which refuses it.
fn deleted(
    language: &dyn FrontEnd,
    text: &str,
    arena: &Arena<'_>,
    lexed: &Lexed,
    captured: &[Captured],
    names: &[&str],
    rewrite: &Rewrite,
) -> Result<Level, (usize, String)> {
    let editing = language.editing();
    let wrapping = Wrapping::new(text, arena, lexed, editing.grouping_bracket);
    let parents: HashMap<NodeId, NodeId> = arena
        .nodes()
        .flat_map(|node| arena.children(node).map(move |child| (child, node)))
        .collect();
    let children = RefCell::new(HashMap::new());
    let mut taken: Vec<Range<usize>> = Vec::with_capacity(captured.len());
    let mut separated: Vec<bool> = Vec::with_capacity(captured.len());
    let mut writes: Vec<String> = Vec::with_capacity(captured.len());
    let mut escapes: Vec<(usize, String)> = Vec::new();
    for found in captured {
        let base = line_indent(text, found.range.start);
        let rendered = render(language, text, arena, found, names, rewrite, lexed, &base)
            .map_err(|why| (found.range.start, why))?;
        for name in &rendered.escaped {
            escapes.push((found.range.start, escaped_note(text, found, names, name)));
        }
        let comment = !rendered.text.trim().is_empty();
        let deletion = Deletion {
            text,
            arena,
            editing,
            wrapping: &wrapping,
            taken: &taken,
            parents: &parents,
            children: &children,
        };
        let (range, took) = deletion.range(&found.range, !comment);
        // A match that takes neither its lines nor a separator leaves a hole where it stood.
        // A statement, or an item the language lets a list simply lose, can be gone; anywhere
        // else what is left can parse and mean something else - in Python, `x = debug + a`
        // becomes `x =  + a`, `return debug` becomes `return` - so it is refused.  The items are
        // an allowlist, so a position nobody thought of is refused rather than let through.
        if !took {
            let matched = wrapping.widened(&(0..text.len()), &found.range);
            let parent = deletion.parent(&matched);
            // A statement is a node in one of the statement lists the adapter marks.
            let statement = arena
                .nodes_within(matched.clone())
                .next()
                .is_some_and(|node| arena.list(node).is_some());
            if !statement && !editing.droppable_items.contains(&arena.kind(parent)) {
                return Err((
                    found.range.start,
                    "removing this match would leave what holds it without it - an operator, a \
                     call, a subscript, a slice, or a return, yield or raise - which may still \
                     parse but would mean something else: remove the whole of what holds it, \
                     or narrow the pattern so that it does not match here"
                        .to_owned(),
                ));
            }
        }
        // The last of a run of list items, each of which took the separator after it, has none
        // left to take, so the run takes the one before it, if its parent holds one.
        if !took {
            let mut first = taken.len();
            while first > 0 && taken[first - 1].end == range.start && separated[first - 1] {
                first -= 1;
            }
            if first < taken.len() {
                let floor = first.checked_sub(1).map_or(0, |before| taken[before].end);
                if let Some(start) =
                    deletion.before(&found.range, taken[first].start, floor, !comment)
                {
                    taken[first].start = start;
                }
            }
        }
        separated.push(took);
        if comment {
            let rest = &text[range.end..line_end(text, range.end)];
            let rest = rest.trim();
            if !rest.is_empty() && !wrapping.comment_after(range.end) {
                return Err((
                    found.range.start,
                    format!(
                        "the rewrite is a comment, and {rest:?} follows the match on its line, so \
                         the comment would swallow that code: narrow the pattern so that it does \
                         not match here, or delete the match instead"
                    ),
                ));
            }
        }
        taken.push(range);
        writes.push(if comment {
            rendered.text
        } else {
            String::new()
        });
    }
    // A match taking its whole line may start before an earlier one on that line ends; the
    // earlier one then takes in the start of the line, and the later one starts where it ends,
    // so that each is written once and the line goes whole.
    for index in (1..taken.len()).rev() {
        if taken[index].start < taken[index - 1].end {
            taken[index - 1].start = taken[index - 1].start.min(taken[index].start);
            taken[index].start = taken[index - 1].end.min(taken[index].end);
        }
    }
    // A list the language needs a separator after a lone item in, left with one item and none
    // after it, would be that item alone, so the separator that keeps it a list is written.
    let mut parts: Vec<(Range<usize>, String)> = taken.into_iter().zip(writes).collect();
    let separator = editing.item_separator.to_string();
    for at in lone_items(text, arena, editing, &wrapping, &parents, captured, &parts) {
        let index = parts.partition_point(|(range, _)| range.start < at);
        parts.insert(index, (at..at, separator.clone()));
    }
    Ok(Level {
        questioned: escapes,
        ..level(text, &parts)
    })
}

/// `changes` in order of where they start, each range once: two matches can ask for the same
/// change, as two statements on a block's header line both ask for the block to be given lines
/// of its own.
fn in_order(mut changes: Vec<(Range<usize>, String)>) -> Vec<(Range<usize>, String)> {
    changes.sort_by_key(|(range, _)| range.start);
    changes.dedup_by(|a, b| a.0 == b.0);
    changes
}

/// `text` with each of `parts` written over its range, which are in order and do not overlap, and
/// each range's old and new place; nothing questioned.
fn level(text: &str, parts: &[(Range<usize>, String)]) -> Level {
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut edits = Vec::with_capacity(parts.len());
    for (range, written) in parts {
        out.push_str(&text[copied..range.start]);
        let base = out.len();
        out.push_str(written);
        edits.push((range.clone(), base..out.len()));
        copied = range.end;
    }
    out.push_str(&text[copied..]);
    Level {
        text: out,
        edits,
        questioned: Vec::new(),
    }
}

/// Where to write a separator so that each list the deletions in `parts` leave with one item,
/// of a kind the language needs a separator after a lone item in, stays that list - in Python, a
/// tuple: after that item, unless a separator after it survives.  A list left with none is left
/// to the parse check where it has no brackets; Python's is the empty tuple where it has.
fn lone_items(
    text: &str,
    arena: &Arena<'_>,
    editing: &Editing,
    wrapping: &Wrapping<'_>,
    parents: &HashMap<NodeId, NodeId>,
    captured: &[Captured],
    parts: &[(Range<usize>, String)],
) -> Vec<usize> {
    let whole = 0..text.len();
    // `parts` are in order and do not overlap, so the one that could hold `at` is found by search.
    let holding = |at: usize| {
        let index = parts.partition_point(|(range, _)| range.start <= at);
        index
            .checked_sub(1)
            .map(|index| &parts[index].0)
            .filter(|range| range.contains(&at))
    };
    let gone = |at: usize| holding(at).is_some();
    let deletion = Deletion {
        text,
        arena,
        editing,
        wrapping,
        taken: &[],
        parents,
        children: &RefCell::new(HashMap::new()),
    };
    let mut lists: Vec<NodeId> = captured
        .iter()
        .map(|found| deletion.parent(&wrapping.widened(&whole, &found.range)))
        .filter(|&parent| editing.lone_item_separated.contains(&arena.kind(parent)))
        .collect();
    lists.sort_unstable_by_key(|list| arena.range(*list).start);
    lists.dedup();
    let mut separators = Vec::new();
    for list in lists {
        let items: Vec<Range<usize>> = arena
            .children(list)
            .map(|item| wrapping.widened(&whole, &arena.range(item)))
            .collect();
        let left: Vec<&Range<usize>> = items.iter().filter(|item| !gone(item.start)).collect();
        let ([item], true) = (&left[..], items.len() > 1) else {
            continue;
        };
        // The next byte after the item that is neither whitespace nor deleted.
        let mut next = Some(item.end).filter(|&at| at < text.len());
        while let Some(at) = next {
            next = match holding(at) {
                Some(range) => Some(range.end),
                None if text.as_bytes()[at].is_ascii_whitespace() => Some(at + 1),
                None => break,
            }
            .filter(|&at| at < text.len());
        }
        if next.is_none_or(|at| !text[at..].starts_with(editing.item_separator)) {
            separators.push(item.end);
        }
    }
    separators
}

/// Where the line holding `offset` ends: its line break, or the end of `text`.
fn line_end(text: &str, offset: usize) -> usize {
    text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at)
}

/// Whether a match's statements start the block they are in, and whether they end it.
#[derive(Clone, Copy)]
struct BlockEdges {
    starts: bool,
    ends: bool,
}

/// What one match of a rewrite with no code takes from the file, given what the matches before
/// it in the same file took.
struct Deletion<'a, 'text> {
    text: &'a str,
    arena: &'a Arena<'text>,
    /// The language's rules: its separators, above all.
    editing: &'a Editing,
    wrapping: &'a Wrapping<'a>,
    /// What the matches before took, in order.
    taken: &'a [Range<usize>],
    /// Each node's parent.
    parents: &'a HashMap<NodeId, NodeId>,
    /// The ranges of each parent's children, in order, as [`holds`](Deletion::holds) needs them.
    children: &'a RefCell<HashMap<NodeId, Vec<Range<usize>>>>,
}

impl Deletion<'_, '_> {
    /// What deleting `found` takes: the match with the brackets that only wrap it, and its whole
    /// lines where `whole_lines` and it stands alone on them, or else one separator its parent
    /// holds next to it; and whether it took either.  `whole_lines` is false for a comment
    /// written in place of the match, which keeps its line and so may take no comma from
    /// another; [`before`](Deletion::before) calls the same choice `across_lines`.
    fn range(&self, found: &Range<usize>, whole_lines: bool) -> (Range<usize>, bool) {
        let text = self.text;
        let matched = self.wrapping.widened(&(0..text.len()), found);
        let floor = self.taken.last().map_or(0, |taken| taken.end);
        let parent = self.parent(&matched);
        // The separator after the match, if its parent holds one there: on the same line for a
        // statement separator, and for an item separator anywhere before the next code where
        // `whole_lines`, since it separates the item from its neighbour wherever the line breaks
        // fall.  A comment written in place of the item takes none from another line, which it
        // would join.
        let after = {
            let rest = &text[matched.end..];
            let at = matched.end + rest.len() - rest.trim_start().len();
            (at < text.len()
                && self.separator(parent, at)
                && (self.item_separator(at) && whole_lines
                    || !text[matched.end..at].contains('\n')))
            .then_some(at)
        };
        let line_start = text[..matched.start].rfind('\n').map_or(0, |at| at + 1);
        let end = line_end(text, matched.end);
        // A match whose comma starts the next line is not alone on its lines: taking them would
        // leave that comma with nothing before it.
        if whole_lines && after.is_none_or(|at| at < end) {
            let past = after.map_or(matched.end, |at| at + self.separator_len(at));
            let alone_after =
                text[past..end].trim().is_empty() || self.wrapping.comment_after(past);
            // Only the matches taken last can reach back onto this line: their ends only grow.
            let near: Vec<&Range<usize>> = self
                .taken
                .iter()
                .rev()
                .take_while(|taken| taken.end > line_start)
                .collect();
            let alone_before = (line_start..matched.start).all(|at| {
                text.as_bytes()[at].is_ascii_whitespace()
                    || near.iter().any(|taken| taken.contains(&at))
            });
            if alone_before && alone_after {
                let lines = line_start..(end + 1).min(text.len());
                return (self.whole_lines(lines, self.block_edges(&matched)), true);
            }
        }
        let before = self.before(found, matched.start, floor, whole_lines);
        // An item separator with only whitespace between it and a closing `)`, `]` or `}` is the
        // list's trailing one.  The bracket is told by its character, not from the lexer's
        // brackets, since an interpolated string's field brace closes the list too and is not
        // one of them.  Accepted limitation: a language whose lists close with another bracket
        // needs this asked of its front end before its trailing separators are told apart.
        let trailing_comma = after.is_some_and(|at| {
            self.item_separator(at)
                && matches!(
                    text[at + self.separator_len(at)..]
                        .trim_start()
                        .as_bytes()
                        .first(),
                    Some(b')' | b']' | b'}')
                )
        });
        match (after, before) {
            // A comment written in place of the item stands before the trailing comma, which
            // ends its line; otherwise the item takes the comma before it, keeping the trailing
            // one as the list's layout.
            (Some(_), Some(start)) if trailing_comma && whole_lines => (start..matched.end, true),
            (Some(at), _) => {
                // The spaces after a separator go with it while code follows on the line.
                let past = at + self.separator_len(at);
                let rest = &text[past..];
                let spaces = rest.len() - rest.trim_start_matches([' ', '\t']).len();
                let spaces = match rest[spaces..].chars().next() {
                    None | Some('\n' | '\r') => 0,
                    Some(_) if self.wrapping.comment_at(past + spaces) => 0,
                    Some(_) => spaces,
                };
                (matched.start..past + spaces, true)
            }
            (None, Some(start)) => (start..matched.end, true),
            (None, None) => (matched, false),
        }
    }

    /// Where deleting from `start` back to the separator before it would start, if the parent of
    /// `found` holds a separator there after `floor`, which earlier matches took up to: on the
    /// same line for a semicolon, and for a comma unless `across_lines`.  The spaces before the
    /// separator go with it.
    fn before(
        &self,
        found: &Range<usize>,
        start: usize,
        floor: usize,
        across_lines: bool,
    ) -> Option<usize> {
        let text = self.text;
        let parent = self.parent(&self.wrapping.widened(&(0..text.len()), found));
        let floor = floor.min(start);
        let at = floor + text[floor..start].trim_end().len();
        // A separator in a comment is no separator, and one with a comment between it and the
        // match is not taken, since the comment would go with it.
        let separator = text[floor..at]
            .chars()
            .next_back()
            .map(|c| at - c.len_utf8())
            .filter(|&at| {
                !self.in_comment(at)
                    && self.separator(parent, at)
                    && (self.item_separator(at) && across_lines || !text[at..start].contains('\n'))
            })?;
        Some(floor + text[floor..separator].trim_end_matches([' ', '\t']).len())
    }

    /// Whether `at` lies inside a comment.
    fn in_comment(&self, at: usize) -> bool {
        let comments = &self.wrapping.lexed.comments;
        let index = comments.partition_point(|comment| comment.start <= at);
        index > 0 && comments[index - 1].contains(&at)
    }

    /// Whether `at` is the language's item separator.
    fn item_separator(&self, at: usize) -> bool {
        self.text[at..].starts_with(self.editing.item_separator)
    }

    /// The length of the separator at `at`, which is either of the language's.
    fn separator_len(&self, at: usize) -> usize {
        self.text[at..].chars().next().map_or(0, char::len_utf8)
    }

    /// Whether `at` is a separator of the language's, of items or of statements, that `parent`
    /// holds between its children.
    fn separator(&self, parent: NodeId, at: usize) -> bool {
        let editing = self.editing;
        let rest = &self.text[at..];
        (rest.starts_with(editing.item_separator)
            || editing
                .statement_separator
                .is_some_and(|c| rest.starts_with(c)))
            && self.holds(parent, at)
    }

    /// `lines`, the whole lines a match stands alone on, with what goes with them: the comment
    /// lines after a block the match ends with, indented into it, which describe code that is
    /// gone; and the blank lines either side that would otherwise be left as a gap of their own.
    /// Between code, where blank lines stand both before and after, the narrower run goes, so the
    /// wider gap is left; at the start or the end of the file, the blank lines at that edge go.
    /// `edges` says whether the match starts its block and whether it ends it: a match that
    /// starts one takes the blank lines after it, which would otherwise open the block, and one
    /// that ends one takes those before it, which would otherwise close it, leaving those after,
    /// which part the block from what follows.
    fn whole_lines(&self, lines: Range<usize>, edges: BlockEdges) -> Range<usize> {
        let text = self.text;
        let indent = |at: usize| {
            let line = &text[at..line_end(text, at)];
            line.len() - line.trim_start_matches([' ', '\t']).len()
        };
        let blank = |at: usize| text[at..line_end(text, at)].trim().is_empty();
        let next_line = |at: usize| (line_end(text, at) + 1).min(text.len());
        let mut end = lines.end;
        // The lines without their final line break, which a last line may not have.
        let body = text[lines.clone()].trim_end_matches(['\n', '\r']);
        let last_line = lines.start + body.rfind('\n').map_or(0, |at| at + 1);
        let base = indent(lines.start);
        if indent(last_line) > base {
            let mut at = end;
            while at < text.len() {
                if self.wrapping.comment_after(at) && indent(at) > base {
                    end = next_line(at);
                } else if !blank(at) {
                    break;
                }
                at = next_line(at);
            }
        }
        // The blank lines either side: those before, back to where the line before them
        // starts, and those after, to where the line after them starts.
        let mut start = lines.start;
        let mut before = 0;
        while start > 0 {
            let previous = text[..start - 1].rfind('\n').map_or(0, |at| at + 1);
            if !blank(previous) {
                break;
            }
            (start, before) = (previous, before + 1);
        }
        let (mut past, mut after) = (end, 0);
        while past < text.len() && blank(past) {
            (past, after) = (next_line(past), after + 1);
        }
        // At the start or the end of the file, the blank lines at that edge go too, so that none
        // are left there.  Between code, the gap that is left is the wider of the two, so that the
        // file's own spacing stands: deleting a class's last method leaves the class's gap.  At
        // a block's edge, the blank lines on its inner side go, unless a comment stands at the
        // edge, between the match and the block's header or its end: the comment is then the
        // edge, and the gap is between it and code.
        // A comment indented less than the match stands outside its block, so is no edge of it.
        let comment_at = |at: usize| self.wrapping.comment_after(at) && indent(at) >= base;
        let starts = edges.starts
            && !(start > 0 && comment_at(text[..start - 1].rfind('\n').map_or(0, |at| at + 1)));
        let ends = edges.ends && !(past < text.len() && comment_at(past));
        let narrower_before = before > 0 && after > 0 && before < after;
        if start == 0 || past == text.len() {
            start..past
        } else if starts && !ends {
            lines.start..past
        } else if ends && !starts || narrower_before {
            start..end
        } else if before > 0 && after > 0 {
            lines.start..past
        } else {
            lines.start..end
        }
    }

    /// Whether the statements `matched` holds start the block they are in and whether they end
    /// it, from the list of statements the adapter marks; neither where it holds no statement.
    fn block_edges(&self, matched: &Range<usize>) -> BlockEdges {
        let arena = self.arena;
        let none = BlockEdges {
            starts: false,
            ends: false,
        };
        // Pre-order, so the first node in a list is the outermost statement the match starts
        // with; the rest of the match's statements are its siblings in the same list.
        let Some(first) = arena
            .nodes_within(matched.clone())
            .find(|&node| arena.list(node).is_some())
        else {
            return none;
        };
        let list = arena.list(first);
        let Some(&parent) = self.parents.get(&first) else {
            return none;
        };
        let mut siblings = arena
            .children(parent)
            .filter(|&child| arena.list(child) == list)
            .map(|child| arena.range(child));
        let Some(opening) = siblings.next() else {
            return none;
        };
        let closing = siblings.last().unwrap_or_else(|| opening.clone());
        BlockEdges {
            starts: opening.start >= matched.start,
            ends: closing.end <= matched.end,
        }
    }

    /// The deepest node whose range holds `range` and is wider than it: from the first node
    /// inside `range`, found by search, up through the parents until one reaches beyond it.
    fn parent(&self, range: &Range<usize>) -> NodeId {
        let arena = self.arena;
        let Some(mut node) = arena.nodes_within(range.clone()).next() else {
            return arena.root();
        };
        while let Some(&parent) = self.parents.get(&node) {
            node = parent;
            let held = arena.range(node);
            if held.start < range.start || range.end < held.end {
                break;
            }
        }
        node
    }

    /// Whether `at` is a separator `parent` holds between its children: inside its range and
    /// inside none of theirs.
    fn holds(&self, parent: NodeId, at: usize) -> bool {
        let arena = self.arena;
        let range = arena.range(parent);
        if !(range.start <= at && at < range.end || parent == arena.root()) {
            return false;
        }
        // Each parent's children's ranges, gathered once and in order, so `at` is found among
        // them by search.
        let mut children = self.children.borrow_mut();
        let ranges = children
            .entry(parent)
            .or_insert_with(|| arena.children(parent).map(|c| arena.range(c)).collect());
        let index = ranges.partition_point(|child| child.start <= at);
        !index
            .checked_sub(1)
            .is_some_and(|index| ranges[index].contains(&at))
    }
}

/// The first comment in `found` that the rewrite drops: in no capture it writes back, not at
/// the edge of one of the match's own brackets, carried with it, and not in layout `rendered`
/// carried between two holes.
fn dropped_comment<'a>(
    lexed: &'a Lexed,
    found: &Captured,
    edges: &[Range<usize>],
    rendered: &Rendered,
    rewrite: &Rewrite,
    names: &[&str],
) -> Option<&'a Range<usize>> {
    let within = |outer: &Range<usize>, comment: &Range<usize>| {
        outer.start <= comment.start && comment.end <= outer.end
    };
    lexed.comments.iter().find(|comment| {
        within(&found.range, comment)
            && !edges.contains(comment)
            && !rendered.carried.iter().any(|gap| within(gap, comment))
            && !found
                .captures
                .iter()
                .zip(&found.left_out)
                .take(rewrite_names(rewrite, names))
                .any(|(capture, left)| {
                    held_pieces(capture, left)
                        .iter()
                        .any(|piece| within(piece, comment))
                })
    })
}

/// `capture`'s range less each of `left_out`, the stretches of the file a capture holds.
fn held_pieces(capture: &Range<usize>, left_out: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut pieces = Vec::new();
    let mut from = capture.start;
    for out in left_out {
        pieces.push(from..out.start);
        from = out.end;
    }
    pieces.push(from..capture.end);
    pieces
}

/// What a question says of `name`'s value in `found`, escaped to stay text in a string.
fn escaped_note(text: &str, found: &Captured, names: &[&str], name: &str) -> String {
    let index = names
        .iter()
        .position(|n| *n == name)
        .expect("every site's name was asked for");
    format!(
        "what ${name} captured, {:?}, holds what the string it is written into would read as its \
         end or as code - a quote, a backslash, a line break, or a brace in an f-string - so it \
         was escaped, and the string holds the text as captured: if the code was meant to run, \
         write the hole outside the string in the rewrite",
        held_pieces(&found.captures[index], &found.left_out[index])
            .iter()
            .map(|piece| &text[piece.clone()])
            .collect::<String>()
    )
}

/// The first capture in `after`, the file's new text, written where Python reads it with what
/// surrounds it - `x + 1` into `$a * 2` - so that the code would mean something other than the
/// template says: each code site should still be code of its own, one node, or for a sequence a
/// run of them.  It is refused, named at its match's start in `before`, the text the matches were
/// found in, with the template as it would work: brackets round the hole.  Brackets are not added
/// here, since that would write something other than the template.
fn regrouped(
    before: &Before<'_>,
    after: (&str, &Arena<'_>),
    sites: &[WrittenSite],
    rewrite: &Rewrite,
) -> Option<(usize, String)> {
    let (out, arena) = after;
    let code = CodeIndex::of(arena);
    let lexed = before.language.lex(out);
    let continuation = before.language.editing().line_continuation;
    let site = sites.iter().find(|site| {
        // Comments a block's statements took with them ([`leading_comments`]) are no code.
        let range = past_comments(out, &lexed, &site.range);
        let whole = unwrapped(out, &lexed, continuation, &range)
            .iter()
            .any(|range| code.whole(range))
            || (site.sequence && is_run(out, &lexed, continuation, &code, &range));
        // A tuple's own brackets are part of it, so one the rewrite brackets, `wrap(($x))`, is
        // whole only with them.  Brackets that make some other node - a call's, in `wrap($x)` -
        // do not count, so the node they close must be the kind of code that was captured.
        !whole && !rebracketed(before, &code, out, &lexed, site)
    })?;
    // Brackets round a sequence make its items one tuple, which is not what it captured either,
    // so it is told to stand where its items stand apart instead.
    let remedy = if site.sequence {
        "write the hole where its items stand apart from what is around it, as among a call's \
         arguments, since brackets round it would make them one tuple"
            .to_owned()
    } else {
        format!(
            "put brackets round the hole in the rewrite, as in {:?}",
            bracketed(rewrite, site.site)
        )
    };
    Some((
        before.captured[site.found].range.start,
        format!(
            "what ${} captured, {:?}, would not be code of its own where the rewrite writes it - \
             it would be read together with what stands around it, so the code would mean \
             something other than the rewrite says: {remedy}",
            site.name,
            &out[site.range.clone()],
        ),
    ))
}

/// `range` of `text`, lexed as `lexed`, and each stretch inside the brackets at its ends, layout
/// inside them aside, in turn, outermost first: what a capture that took brackets wrapping it may
/// stand for.  Which brackets only wrap it is not known here - `([1, 2])` is a list in wrapping
/// brackets, whose own are not - so every layer is given, for the caller to find its node among.
fn unwrapped(
    text: &str,
    lexed: &Lexed,
    continuation: Option<char>,
    range: &Range<usize>,
) -> Vec<Range<usize>> {
    let mut layers = vec![range.clone()];
    while let Some(b) = lexed.brackets.iter().find(|b| {
        let range = &layers[layers.len() - 1];
        b.open == range.start && b.close + 1 == range.end
    }) {
        let start =
            layout::forward_over_layout(text, b.open + 1, b.close, &lexed.comments, continuation);
        let end = back_over_layout(text, start, b.close, &lexed.comments, continuation);
        layers.push(start..end);
    }
    layers
}

/// Whether `range` of `text`, lexed as `lexed` and indexed as `code`, is a run of sibling nodes.
/// Its first and last items may each have taken brackets that only wrap them, which no node's
/// range includes, so each place it could start and end, inside any such brackets, is tried.
fn is_run(
    text: &str,
    lexed: &Lexed,
    continuation: Option<char>,
    code: &CodeIndex,
    range: &Range<usize>,
) -> bool {
    let mut starts = vec![range.start];
    while let Some(b) = lexed
        .brackets
        .iter()
        .find(|b| b.open == starts[starts.len() - 1])
    {
        starts.push(layout::forward_over_layout(
            text,
            b.open + 1,
            b.close,
            &lexed.comments,
            continuation,
        ));
    }
    let mut ends = vec![range.end];
    while let Some(b) = lexed
        .brackets
        .iter()
        .find(|b| b.close + 1 == ends[ends.len() - 1])
    {
        ends.push(back_over_layout(
            text,
            b.open + 1,
            b.close,
            &lexed.comments,
            continuation,
        ));
    }
    starts.iter().any(|&start| {
        ends.iter()
            .any(|&end| start <= end && code.run(&(start..end)))
    })
}

/// Whether `site`, written into `out`, lexed as `lexed` and indexed as `code`, stands whole once
/// the brackets round it with only layout between are taken in: some such bracketed stretch is a
/// node of a kind the capture's code, in `before`, was too.
fn rebracketed(
    before: &Before<'_>,
    code: &CodeIndex,
    out: &str,
    lexed: &Lexed,
    site: &WrittenSite,
) -> bool {
    let continuation = before.language.editing().line_continuation;
    let mut range = site.range.clone();
    let mut wrapped = Vec::new();
    while let Some(b) = lexed.brackets.iter().find(|b| {
        let comments = &lexed.comments;
        b.open < range.start
            && range.end <= b.close
            && layout::forward_over_layout(out, b.open + 1, b.close, comments, continuation)
                == range.start
            && back_over_layout(out, range.end, b.close, comments, continuation) == range.end
    }) {
        range = b.open..b.close + 1;
        wrapped.push(range.clone());
    }
    if wrapped.is_empty() {
        return false;
    }
    let index = before
        .names
        .iter()
        .position(|name| *name == site.name)
        .expect("every site's name was asked for");
    let layers = unwrapped(
        before.text,
        before.lexed,
        continuation,
        &before.captured[site.found].captures[index],
    );
    let captured_kinds: Vec<Kind> = layers
        .iter()
        .flat_map(|layer| {
            before
                .arena
                .nodes_within(layer.clone())
                .filter(move |&node| before.arena.range(node) == *layer)
                .map(|node| before.arena.kind(node))
        })
        .collect();
    wrapped.iter().any(|range| {
        code.kinds(range)
            .iter()
            .any(|kind| captured_kinds.contains(kind))
    })
}

/// The line of `rewrite`'s template that holds its `site`th site, with brackets round the site,
/// without its indentation, which a message has no use for.
fn bracketed(rewrite: &Rewrite, site: usize) -> String {
    let text = rewrite.text();
    let written = &rewrite.sites()[site].written;
    let start = text[..written.start]
        .rfind(['\n', '\r'])
        .map_or(0, |i| i + 1);
    let end = text[written.end..]
        .find(['\n', '\r'])
        .map_or(text.len(), |i| written.end + i);
    format!(
        "{}({}){}",
        &text[start..written.start],
        &text[written.clone()],
        &text[written.end..end]
    )
    .trim()
    .to_owned()
}

/// How many of `names` the rewrite writes: they come first, the pattern's other names after.
fn rewrite_names(rewrite: &Rewrite, names: &[&str]) -> usize {
    names
        .iter()
        .take_while(|name| rewrite.sites().iter().any(|site| site.name == **name))
        .count()
}

/// Where a parsed file's code stands, gathered in one walk so that each written site is looked up
/// rather than searched for: every node's range, and for each offset the parents of the nodes
/// that start or end there, and of each token that divides a list ([`Arena::divides`]), which a
/// sequence may start or end with.
struct CodeIndex {
    ranges: HashMap<(usize, usize), Vec<Kind>>,
    starting: HashMap<usize, Vec<Option<NodeId>>>,
    ending: HashMap<usize, Vec<Option<NodeId>>>,
}

impl CodeIndex {
    fn of(arena: &Arena<'_>) -> CodeIndex {
        let mut index = CodeIndex {
            ranges: HashMap::new(),
            starting: HashMap::new(),
            ending: HashMap::new(),
        };
        let mut walk = vec![(arena.root(), None)];
        while let Some((node, parent)) = walk.pop() {
            let range = arena.range(node);
            index
                .ranges
                .entry((range.start, range.end))
                .or_default()
                .push(arena.kind(node));
            index.starting.entry(range.start).or_default().push(parent);
            index.ending.entry(range.end).or_default().push(parent);
            // A divider among the node's own tokens, not its children's, is the node's item-like.
            let children: Vec<Range<usize>> = arena
                .children(node)
                .map(|child| arena.range(child))
                .collect();
            for token in arena.tokens_in(range.clone()) {
                let at = arena.token_range(token);
                if arena.divides(token)
                    && !children
                        .iter()
                        .any(|child| child.start <= at.start && at.end <= child.end)
                {
                    index.starting.entry(at.start).or_default().push(Some(node));
                    index.ending.entry(at.end).or_default().push(Some(node));
                }
            }
            walk.extend(arena.children(node).map(|child| (child, Some(node))));
        }
        index
    }

    /// Whether `range` is exactly one node.
    fn whole(&self, range: &Range<usize>) -> bool {
        self.ranges.contains_key(&(range.start, range.end))
    }

    /// The kinds of the nodes that are exactly `range`, none if no node is.
    fn kinds(&self, range: &Range<usize>) -> &[Kind] {
        self.ranges
            .get(&(range.start, range.end))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether `range` is a run of sibling nodes: one starting where it starts and one ending
    /// where it ends, under the same parent, so that nothing but separators stands between them.
    fn run(&self, range: &Range<usize>) -> bool {
        let (Some(first), Some(last)) =
            (self.starting.get(&range.start), self.ending.get(&range.end))
        else {
            return false;
        };
        first.iter().any(|parent| last.contains(parent))
    }
}

/// The rewrite of one match: the template indented, and its line breaks spelled, for where the
/// match stands, each site written with what its name captured; where each code site was
/// written in it; the file's layout carried between two holes; and the names whose values were
/// escaped to stay text in a string.
///
/// Where the template writes two holes next to each other inside a bracket, with only layout and
/// the same code between them as the file has between their captures, the file's layout stands
/// there: inside a bracket a line break means nothing, so it is kept as written.  A value written
/// into a string is escaped as the string needs to hold it as text; one that cannot be, or that
/// still changes the literal's token structure, is refused, with why.
///
/// `base` is the indentation of the block the match is in, which its later lines take: the
/// match's line's, unless [`lines`] lays the match out on lines of its own.  A capture of
/// statements the template writes where they need lines of their own is given them in the
/// template, as [`lines`] lays them out, or refused where it cannot.
#[expect(
    clippy::too_many_arguments,
    reason = "the match, its file and its language, and the rewrite, as a render needs them"
)]
fn render(
    language: &dyn FrontEnd,
    text: &str,
    arena: &Arena<'_>,
    found: &Captured,
    names: &[&str],
    rewrite: &Rewrite,
    lexed: &Lexed,
    base: &str,
) -> Result<Rendered, String> {
    // A name that captured nothing writes nothing, and takes with it in code what its site takes
    // when empty: the template is rendered without them, each site kept known by its index in
    // the template as written.
    let empty: Vec<bool> = rewrite
        .sites()
        .iter()
        .map(|site| {
            let index = names
                .iter()
                .position(|name| *name == site.name)
                .expect("every site's name was asked for");
            !site.in_literal && found.captures[index].is_empty()
        })
        .collect();
    let written_empty = brackets_written_empty(text, lexed, found, names, rewrite);
    let without = empty
        .contains(&true)
        .then(|| rewrite.without(&empty, &written_empty));
    let (rewrite, kept) = match &without {
        Some((reduced, kept)) => (reduced, Some(kept)),
        None => (rewrite, None),
    };
    let job = Job {
        language,
        text,
        arena,
        found,
        names,
        rewrite,
        lexed,
        base,
    };
    let marked = job.marked()?;
    let items = job.edge_gaps(&marked);
    let gaps = Gaps {
        between: job.gaps(&marked),
        items,
    };
    let mut escaped = Vec::new();
    let (written, code) = job.fill(&marked, &gaps, None, &mut escaped)?;
    if rewrite.sites().iter().any(|site| site.in_literal)
        && language.token_kinds(&written)
            != language.token_kinds(&job.fill(&marked, &gaps, Some("x"), &mut escaped)?.0)
    {
        let interpolated: Vec<String> = rewrite
            .sites()
            .iter()
            .filter(|site| site.in_literal)
            .map(|site| format!("${}", site.name))
            .collect();
        return Err(format!(
            "writing what {} captured here into a comment would end it - a line break - so \
             what follows would be read as code: narrow the pattern so that such values do not \
             match",
            interpolated.join(" and ")
        ));
    }
    let code = match kept {
        Some(kept) => code
            .into_iter()
            .map(|(range, sequence, name, site)| (range, sequence, name, kept[site]))
            .collect(),
        None => code,
    };
    let carried: Vec<Range<usize>> = gaps
        .between
        .into_iter()
        .flatten()
        .chain(gaps.items.into_iter().map(|(_, gap)| gap))
        .flat_map(|gap| gap.carried)
        .collect();
    let header = Header {
        text,
        arena,
        lexed,
        found,
        names,
        carried: &carried,
    };
    let (written, code, headers) = header.carry(written, code);
    Ok(Rendered {
        text: written,
        code,
        carried: carried.into_iter().chain(headers).collect(),
        escaped,
    })
}

/// What carrying a match's header comments reads: the file, the match and its captures, and the
/// layout already carried between holes.
struct Header<'a> {
    text: &'a str,
    arena: &'a Arena<'a>,
    lexed: &'a Lexed,
    found: &'a Captured,
    names: &'a [&'a str],
    carried: &'a [Range<usize>],
}

impl Header<'_> {
    /// `written`, the rewrite of the match, with each comment that stood after a block's header on
    /// the header's own line carried to the end of the line the rewrite writes before that block,
    /// and `code`, where each code site was written, moved to match; and the comments carried.  Such
    /// a comment is the header's, as `class C:  # noqa` is, so it stays on the header line rather
    /// than going with the block's statements ([`leading_comments`]).  It is carried where the
    /// capture that holds the block's first statement is written at the start of a line, and the
    /// comment is in no capture nor carried already between holes; any other is left for the check
    /// that refuses a dropped comment.
    fn carry(
        &self,
        mut written: String,
        mut code: Vec<CodeSite>,
    ) -> (String, Vec<CodeSite>, Vec<Range<usize>>) {
        let Header {
            text,
            arena,
            lexed,
            found,
            names,
            carried: already,
        } = *self;
        let firsts = block_starts(arena);
        let mut carried = Vec::new();
        let line_start =
            |text: &str, at: usize| text[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1);
        for comment in &lexed.comments {
            if comment.start < found.range.start || found.range.end < comment.end {
                continue;
            }
            // On a line that holds code before it, and in no capture.
            let before = &text[line_start(text, comment.start)..comment.start];
            let within =
                |outer: &Range<usize>| outer.start <= comment.start && comment.end <= outer.end;
            if before.trim().is_empty()
                || found.captures.iter().any(within)
                || already.iter().any(within)
            {
                continue;
            }
            // The capture that starts on the next line holding anything, with nothing but layout
            // between: the block the header opens.
            let Some(index) = found.captures.iter().position(|capture| {
                let between = &text[comment.end..capture.start.max(comment.end)];
                capture.start >= comment.end
                    && between.trim().is_empty()
                    && between.contains(['\n', '\r'])
                    && firsts.contains(&past_comments(text, lexed, capture).start)
            }) else {
                continue;
            };
            let Some(site) = code.iter().position(|(_, _, name, _)| name == names[index]) else {
                continue;
            };
            let at = code[site].0.start;
            let line = line_start(&written, at);
            if !written[line..at].trim().is_empty() || line == 0 {
                continue;
            }
            // The end of the line before, less any space it ends with.
            let mut end = line - 1;
            if written[..end].ends_with('\r') && written[end..].starts_with('\n') {
                end -= 1;
            }
            let end = written[..end].trim_end_matches([' ', '\t']).len();
            let spacing = &before[before.trim_end().len()..];
            let insert = format!("{spacing}{}", &text[comment.clone()]);
            written.insert_str(end, &insert);
            for (range, _, _, _) in &mut code {
                if range.start >= end {
                    *range = range.start + insert.len()..range.end + insert.len();
                }
            }
            carried.push(comment.clone());
        }
        let written = self.carry_blank_lines(written, &mut code, &firsts);
        (written, code, carried)
    }

    /// `written` with the blank lines the file has between a block's header and its first
    /// statement, or the comments that open it, kept before the capture that holds them, where
    /// the rewrite writes it at the start of a line and writes no blank line there itself: a
    /// blank line no capture holds is layout, and between a header and its block the file's
    /// stands, as it does between two statement holes.  `code` is moved to match.
    fn carry_blank_lines(
        &self,
        mut written: String,
        code: &mut [CodeSite],
        firsts: &HashSet<usize>,
    ) -> String {
        let Header {
            text,
            lexed,
            found,
            names,
            ..
        } = *self;
        let line_start =
            |text: &str, at: usize| text[..at].rfind(['\n', '\r']).map_or(0, |i| i + 1);
        let ending = line_ending(text, found.range.start);
        for (index, capture) in found.captures.iter().enumerate() {
            if capture.is_empty() || !firsts.contains(&past_comments(text, lexed, capture).start) {
                continue;
            }
            // The blank lines just above the capture's first line, inside the match.
            let mut blank = 0;
            let mut at = line_start(text, capture.start);
            while at > found.range.start {
                let above = line_start(text, at - 1);
                if above < found.range.start || !text[above..at].trim().is_empty() {
                    break;
                }
                blank += 1;
                at = above;
            }
            if blank == 0 {
                continue;
            }
            let Some(site) = code.iter().position(|(_, _, name, _)| name == names[index]) else {
                continue;
            };
            let place = code[site].0.start;
            let line = line_start(&written, place);
            let written_blank = line > 0 && {
                let above = line_start(&written, line - 1);
                written[above..line].trim().is_empty()
            };
            if line == 0 || !written[line..place].trim().is_empty() || written_blank {
                continue;
            }
            let insert = ending.repeat(blank);
            written.insert_str(line, &insert);
            for (range, _, _, _) in code.iter_mut() {
                if range.start >= line {
                    *range = range.start + insert.len()..range.end + insert.len();
                }
            }
        }
        written
    }
}

/// For each of `rewrite`'s sites, whether the file wrote the brackets round it
/// ([`Site::around`](quaffed_syntax::Site::around)) empty, comments aside, where `found` captured
/// nothing, as `class C():` has them: such brackets stay where every site in them writes nothing,
/// and go where the file wrote none.
fn brackets_written_empty(
    text: &str,
    lexed: &Lexed,
    found: &Captured,
    names: &[&str],
    rewrite: &Rewrite,
) -> Vec<bool> {
    rewrite
        .sites()
        .iter()
        .map(|site| {
            let Some(around) = &site.around else {
                return false;
            };
            let index = names
                .iter()
                .position(|name| *name == site.name)
                .expect("every site's name was asked for");
            let spelled = &rewrite.text()[around.clone()];
            let (Some(open), Some(close)) = (spelled.chars().next(), spelled.chars().last()) else {
                return false;
            };
            // Only layout between them, comments included, which stay with the brackets.
            let at = found.captures[index].start;
            let at = at + (text[at..].len() - text[at..].trim_start().len());
            text[at..].starts_with(open) && {
                let inside = at + open.len_utf8();
                let past = past_comments(text, lexed, &(inside..text.len())).start;
                text[past..].starts_with(close)
            }
        })
        .collect()
}

/// One match to render, with what rendering it reads.
struct Job<'a> {
    language: &'a dyn FrontEnd,
    text: &'a str,
    arena: &'a Arena<'a>,
    found: &'a Captured,
    names: &'a [&'a str],
    rewrite: &'a Rewrite,
    lexed: &'a Lexed,
    /// The indentation of the block the match is in.
    base: &'a str,
}

/// The template with each site a marker that lexes as a name, indented for where the match
/// stands, so that its own strings, brackets and indentation can be read, and each site found
/// again: its text and lexing, each site's marker, and where each marker stands, in order.
struct Marked {
    indented: String,
    own: Lexed,
    markers: Vec<String>,
    at: Vec<(usize, usize)>,
}

impl Job<'_> {
    /// What the site named `name` captured.
    fn capture(&self, name: &str) -> Range<usize> {
        let index = self
            .names
            .iter()
            .position(|n| *n == name)
            .expect("every site's name was asked for");
        self.found.captures[index].clone()
    }

    /// What the site named `name` captured, as the stretches of the file it holds: its range,
    /// less what it left out ([`Captured::left_out`]).
    fn pieces(&self, name: &str) -> Vec<Range<usize>> {
        let index = self
            .names
            .iter()
            .position(|n| *n == name)
            .expect("every site's name was asked for");
        held_pieces(&self.found.captures[index], &self.found.left_out[index])
    }

    fn marked(&self) -> Result<Marked, String> {
        let template = self.rewrite.text();
        let stem = marker_stem(template, self.text);
        let markers: Vec<String> = (0..self.rewrite.sites().len())
            .map(|i| format!("{stem}{i}_"))
            .collect();
        let mut with_markers = String::with_capacity(template.len());
        let mut copied = 0;
        for (site, marker) in self.rewrite.sites().iter().zip(&markers) {
            with_markers.push_str(&template[copied..site.written.start]);
            with_markers.push_str(marker);
            copied = site.written.end;
        }
        with_markers.push_str(&template[copied..]);
        let with_markers = self.laid_out(with_markers, &markers)?;
        let with_markers = self.rebracketed(with_markers, &markers);
        let indented = indent_template(
            self.language,
            &with_markers,
            self.base,
            line_ending(self.text, self.found.range.start),
            local_unit(self.text, self.lexed, &self.found.range).as_deref(),
        );
        let mut at: Vec<(usize, usize)> = markers
            .iter()
            .enumerate()
            .map(|(i, marker)| {
                let place = indented.find(marker).expect("each marker is written once");
                (place, i)
            })
            .collect();
        at.sort_unstable();
        Ok(Marked {
            own: self.language.lex(&indented),
            indented,
            markers,
            at,
        })
    }

    /// `template`, with each site a marker from `markers`, laid out for the statements its code
    /// sites write: where what a site captured needs lines of its own and the template writes
    /// it beside other code on its line, the template is laid out round it as [`lines`] does a
    /// file, in the template's own indentation, or the file's where the template indents
    /// nothing.  A template that does not parse with its markers is left as it is, for the
    /// checks on the file to judge.
    fn laid_out(&self, template: String, markers: &[String]) -> Result<String, String> {
        let needs: Vec<(usize, Needs)> = self
            .rewrite
            .sites()
            .iter()
            .enumerate()
            .filter(|(_, site)| !site.in_literal)
            .filter_map(|(i, site)| {
                let needs = Needs::of(
                    self.text,
                    self.arena,
                    self.lexed,
                    self.language.editing(),
                    &self.capture(&site.name),
                );
                needs.any().then_some((i, needs))
            })
            .collect();
        if needs.is_empty() {
            return Ok(template);
        }
        let Ok(arena) = self.language.parse(&template) else {
            return Ok(template);
        };
        let lexed = self.language.lex(&template);
        let here = local_unit(self.text, self.lexed, &self.found.range);
        let unit = lexed.indent_unit.as_deref().or(here.as_deref());
        let mut changes = Vec::new();
        for (i, needs) in needs {
            let at = template
                .find(&markers[i])
                .expect("each marker is written once");
            let marker = at..at + markers[i].len();
            let Some(slot) =
                Slot::find(&template, &arena, &lexed, self.language.editing(), &marker)
            else {
                continue;
            };
            let layout = slot.lay_out(needs, unit, "\n").map_err(|_| {
                format!(
                    "what ${} captured needs lines of its own where the rewrite writes it, in a \
                     block of the rewrite's written on its header's line, but nothing indents a \
                     block - neither the file nor the rewrite - so the depth to write it at \
                     cannot be derived: write that block of the rewrite on lines of its own, \
                     indented under its header",
                    self.rewrite.sites()[i].name
                )
            })?;
            changes.extend(layout.changes);
        }
        Ok(level(&template, &in_order(changes)).text)
    }

    /// `template`, with each site a marker from `markers`, given the brackets of the match's own
    /// that the template cannot write: a bracket round some of a node's children that is no node
    /// of its own, as round the names a Python `from` import takes, which a pattern ignores and
    /// so a template cannot say what becomes of.  Where the template has a node of the same kind
    /// holding the same holes, its children in the places the bracket's stood - after as many
    /// before it, and before as many after it, as in the file - are put in the file's bracket,
    /// unless a bracket of the node's own holds them already, as a subscript's or a call's does,
    /// so that the layout inside it can be carried as any bracket's is.  A template that does
    /// not parse with its markers is left as it is.
    fn rebracketed(&self, template: String, markers: &[String]) -> String {
        let found = &self.found.range;
        let own: Vec<&Bracket> = self
            .lexed
            .brackets
            .iter()
            .filter(|b| found.start <= b.open && b.close < found.end)
            .filter(|b| {
                !self
                    .found
                    .captures
                    .iter()
                    .any(|c| c.start <= b.open && b.close < c.end)
            })
            .collect();
        if own.is_empty() {
            return template;
        }
        let Ok(parsed) = self.language.parse(&template) else {
            return template;
        };
        let lexed = self.language.lex(&template);
        let wraps: Vec<Wrap<'_>> = own
            .into_iter()
            .filter_map(|bracket| self.wrap(bracket, &template, &parsed, &lexed, markers))
            .collect();
        if wraps.is_empty() {
            return template;
        }
        wrapped(&template, wraps)
    }

    /// Where the template needs `bracket`, the match's own, round a node's children, as
    /// [`rebracketed`](Job::rebracketed) says: the stretch to wrap, and the bracket's opening
    /// and closing; `None` where it needs none.
    fn wrap(
        &self,
        bracket: &Bracket,
        template: &str,
        parsed: &Arena<'_>,
        lexed: &Lexed,
        markers: &[String],
    ) -> Option<Wrap<'_>> {
        let arena = self.arena;
        let found = &self.found.range;
        let sites = self.rewrite.sites();
        let inner = bracket.open + 1..bracket.close;
        // The node the bracket's contents are children of, the deepest holding it all.
        let parent = arena
            .nodes_within(found.clone())
            .filter(|&node| {
                let range = arena.range(node);
                range.start <= bracket.open && bracket.close < range.end
            })
            .last()?;
        // Which of the parent's children the bracket holds, by position: how many stand before
        // it and how many after, so that the template's children in the same places are found
        // however many a sequence hole writes.
        let inside: Vec<bool> = arena
            .children(parent)
            .map(|child| {
                let range = arena.range(child);
                inner.start <= range.start && range.end <= inner.end
            })
            .collect();
        let before = inside.iter().position(|&held| held)?;
        let after = inside.iter().rev().position(|&held| held)?;
        // Where the template writes each hole the bracket holds.
        let at: Option<Vec<Range<usize>>> = self
            .names
            .iter()
            .zip(&self.found.captures)
            .filter(|(_, c)| !c.is_empty() && inner.start <= c.start && c.end <= inner.end)
            .map(|(name, _)| {
                let i = sites
                    .iter()
                    .position(|site| site.name == *name && !site.in_literal)?;
                let start = template.find(&markers[i])?;
                Some(start..start + markers[i].len())
            })
            .collect();
        let at = at.filter(|at| !at.is_empty())?;
        let counterpart = parsed
            .nodes()
            .filter(|&node| parsed.kind(node) == arena.kind(parent))
            .filter(|&node| {
                let range = parsed.range(node);
                at.iter()
                    .all(|a| range.start <= a.start && a.end <= range.end)
            })
            .last()?;
        let children: Vec<Range<usize>> = parsed
            .children(counterpart)
            .map(|child| parsed.range(child))
            .collect();
        let held = children.get(before..children.len().checked_sub(after)?)?;
        let (first, last) = (held.first()?, held.last()?);
        let span = first.start..last.end;
        // A bracket of the node's own - inside it, in none of its children - round them.
        let range = parsed.range(counterpart);
        let already = lexed.brackets.iter().any(|b| {
            range.start <= b.open
                && b.close < range.end
                && b.open < span.start
                && span.end <= b.close
                && !parsed.children(counterpart).any(|child| {
                    let child = parsed.range(child);
                    child.start <= b.open && b.close < child.end
                })
        });
        let text = self.text;
        (!already).then(|| {
            (
                span,
                &text[bracket.open..=bracket.open],
                &text[bracket.close..=bracket.close],
            )
        })
    }
    /// For each site in order, the file's layout to write before it in place of the template's,
    /// where the site and the one before it are both code, the file's stretch between the
    /// captures in the same places taken in its place, as [`positions`](Job::positions) pairs
    /// them, with nothing captured between: between statements, the file's blank
    /// lines, as [`statement_gap`](Job::statement_gap) says; otherwise the template's code in
    /// the file's layout, as [`diffed`] says.
    fn gaps(&self, marked: &Marked) -> Vec<Option<Gap>> {
        let positions = self.positions(marked);
        marked
            .at
            .iter()
            .enumerate()
            .map(|(k, &(place, _))| {
                let &(before, j) = marked.at.get(k.checked_sub(1)?)?;
                let (a, b) = (positions[k - 1].clone()?, positions[k].clone()?);
                let template_gap = before + marked.markers[j].len()..place;
                let file_gap = a.end..b.start;
                let between_others = self
                    .found
                    .captures
                    .iter()
                    .any(|c| !c.is_empty() && c.start < file_gap.end && file_gap.start < c.end);
                let template_comment = marked
                    .own
                    .comments
                    .iter()
                    .any(|c| template_gap.start <= c.start && c.end <= template_gap.end);
                // Holes written in another order take the file's layout between the places they
                // fill, but not a comment in it, which was written about the code beside it.
                let sites = self.rewrite.sites();
                let reordered = self.capture(&sites[j].name) != a
                    || self.capture(&sites[marked.at[k].1].name) != b;
                let file_comment = self
                    .lexed
                    .comments
                    .iter()
                    .any(|c| file_gap.start < c.end && c.start < file_gap.end);
                if between_others || template_comment || reordered && file_comment {
                    return None;
                }
                let in_template = &marked.indented[template_gap.clone()];
                let depth = self.depth(marked, template_gap.start);
                // A line break the template writes outside any bracket ends a statement: the gap
                // is between statements.
                if depth == 0
                    && !one_logical_line(in_template, self.language.editing().line_continuation)
                {
                    return self.statement_gap(file_gap, in_template);
                }
                self.diffed_gap(file_gap, in_template, depth, (true, true))
            })
            .collect()
    }

    /// Between two statement holes, `file_gap` in the file and `template` the template's gap:
    /// the file's blank lines, before the template's own line break and indentation, where
    /// neither has code there, the file no comment and the template no blank line of its own.
    fn statement_gap(&self, file_gap: Range<usize>, template: &str) -> Option<Gap> {
        let file = &self.text[file_gap.clone()];
        let file_comment = self
            .lexed
            .comments
            .iter()
            .any(|c| file_gap.start <= c.start && c.end <= file_gap.end);
        // Each gap runs from the end of one statement's line, through any blank lines, to the
        // next statement's indentation.
        let (file_last, template_first) = (file.rfind('\n')?, template.find('\n')?);
        // Blank lines the template writes there are layout of its own, which stands.
        let template_blank = template.rfind('\n') != Some(template_first);
        (!file_comment
            && !template_blank
            && self.language.code_tokens(template).is_empty()
            && self.language.code_tokens(file).is_empty())
        .then(|| Gap {
            text: format!("{}{}", &file[..=file_last], &template[template_first + 1..]),
            carried: vec![file_gap],
        })
    }

    /// For each site in the template's order, the capture standing in the same place among the
    /// code sites' captures in the file's order: a rewrite that writes its holes in another order
    /// keeps the file's layout between the places, whichever hole fills each.  `None` for a site
    /// written into a literal, and for one whose capture is empty, which has no place of its own;
    /// and for every site where the other captures overlap, as one hole written twice does.
    fn positions(&self, marked: &Marked) -> Vec<Option<Range<usize>>> {
        let sites = self.rewrite.sites();
        let placed = |i: usize| !sites[i].in_literal && !self.capture(&sites[i].name).is_empty();
        let mut ordered: Vec<Range<usize>> = marked
            .at
            .iter()
            .filter(|&&(_, i)| placed(i))
            .map(|&(_, i)| self.capture(&sites[i].name))
            .collect();
        ordered.sort_unstable_by_key(|range| range.start);
        let apart = ordered.windows(2).all(|pair| pair[0].end <= pair[1].start);
        let mut next = ordered.into_iter();
        marked
            .at
            .iter()
            .map(|&(_, i)| {
                if !placed(i) {
                    return None;
                }
                next.next().filter(|_| apart)
            })
            .collect()
    }

    /// How many brackets stand open at `at` in the template where it is written: the template's
    /// own round `at`, and one round the whole match in the file, inside which the rewrite is
    /// written.
    fn depth(&self, marked: &Marked, at: usize) -> usize {
        let found = &self.found.range;
        let enclosed = self
            .lexed
            .brackets
            .iter()
            .any(|b| b.open < found.start && found.end <= b.close);
        marked
            .own
            .brackets
            .iter()
            .filter(|b| b.open < at && at <= b.close)
            .count()
            + usize::from(enclosed)
    }

    /// The file's stretch `file_gap` rewritten to hold the code of `template`, the template's
    /// stretch in its place, which starts `depth` brackets deep, in as much of the file's layout
    /// as [`diffed`] keeps.  `None` where it keeps none, or where the result would lex otherwise
    /// beside the code either side, as a word written against a name would.
    fn diffed_gap(
        &self,
        file_gap: Range<usize>,
        template: &str,
        depth: usize,
        code_around: (bool, bool),
    ) -> Option<Gap> {
        let file = &self.text[file_gap.clone()];
        let (written, copied) = diffed(self.language, file, template, depth, code_around)?;
        let text = self.text;
        // What stands either side, only as far as it could run into a token: a word's or a
        // number's character as `a`, a dot as itself, anything else, a quote included, as
        // nothing, so that a string or comment the stretch starts or ends beside is not read.
        let stand_in = |c: Option<char>| match c {
            Some(c) if c.is_alphanumeric() || c == '_' => Some('a'),
            Some('.') => Some('.'),
            _ => None,
        };
        let before = stand_in(text[..file_gap.start].chars().next_back());
        let after = stand_in(text[file_gap.end..].chars().next());
        let beside = |middle: &str| {
            let mut stretch = String::new();
            stretch.extend(before);
            stretch.push_str(middle);
            stretch.extend(after);
            stretch
        };
        if layout_free_tokens(self.language, &beside(&written))
            != layout_free_tokens(self.language, &beside(template))
        {
            return None;
        }
        Some(Gap {
            text: written,
            carried: copied
                .into_iter()
                .map(|range| file_gap.start + range.start..file_gap.start + range.end)
                .collect(),
        })
    }

    /// The stretches of the template before its first code site and after its last, each with
    /// what to write in its place: the template's code in the file's layout, from the match's
    /// start to what the first site captured, or from what the last captured to the match's end,
    /// as [`diffed_gap`](Job::diffed_gap) writes it, where neither holds a capture or a comment of
    /// the template's, and the template's ends no statement.
    fn edge_gaps(&self, marked: &Marked) -> Vec<(Range<usize>, Gap)> {
        let template = marked.indented.as_str();
        let found = &self.found.range;
        let (Some(&(first_place, _)), Some(&(last_place, last))) =
            (marked.at.first(), marked.at.last())
        else {
            return Vec::new();
        };
        let positions = self.positions(marked);
        let mut edges = Vec::new();
        let mut consider = |stretch: Range<usize>, file_gap: Range<usize>, around: (bool, bool)| {
            let in_template = &template[stretch.clone()];
            let depth = self.depth(marked, stretch.start);
            let captured = self
                .found
                .captures
                .iter()
                .any(|c| !c.is_empty() && c.start < file_gap.end && file_gap.start < c.end);
            let commented = marked
                .own
                .comments
                .iter()
                .any(|c| stretch.start < c.end && c.start < stretch.end);
            if in_template == &self.text[file_gap.clone()]
                || captured
                || commented
                || depth == 0
                    && !one_logical_line(in_template, self.language.editing().line_continuation)
            {
                return;
            }
            edges.extend(
                self.diffed_gap(file_gap, in_template, depth, around)
                    .map(|gap| (stretch, gap)),
            );
        };
        if let Some(capture) = positions.first().cloned().flatten()
            && found.start <= capture.start
        {
            consider(0..first_place, found.start..capture.start, (false, true));
        }
        if let Some(capture) = positions.last().cloned().flatten()
            && capture.end <= found.end
        {
            let end = last_place + marked.markers[last].len();
            consider(end..template.len(), capture.end..found.end, (true, false));
        }
        edges
    }

    /// The template filled: each code site with its capture, moved to its depth, each literal
    /// site with `filler` if given, or else its capture escaped as its string needs, naming each
    /// escaped value's site in `escaped`; with where each code site was written.
    fn fill(
        &self,
        marked: &Marked,
        gaps: &Gaps,
        filler: Option<&str>,
        escaped: &mut Vec<String>,
    ) -> Result<(String, Vec<CodeSite>), String> {
        let mut out = String::with_capacity(marked.indented.len());
        let mut code = Vec::new();
        let mut copied = 0;
        for (k, &(place, i)) in marked.at.iter().enumerate() {
            let site = &self.rewrite.sites()[i];
            match &gaps.between[k] {
                Some(gap) => out.push_str(&gap.text),
                None => gaps.copy(&mut out, &marked.indented, copied..place),
            }
            let value = if !site.in_literal {
                // On the template's first line, the line is the file's, up to the match, in the
                // block the match is in.
                let base = if out.contains(['\n', '\r']) {
                    line_indent(&out, out.len())
                } else {
                    self.base.to_owned()
                };
                // A sequence that took the items around one found by its key writes them without
                // it, and without what separated it from the item before.
                self.pieces(&site.name)
                    .iter()
                    .map(|piece| moved(self.text, piece, &base, self.lexed))
                    .collect()
            } else if let Some(filler) = filler {
                filler.to_owned()
            } else {
                // What it captured, as a code site writes it: without what it left out.
                let value: String = self
                    .pieces(&site.name)
                    .iter()
                    .map(|piece| &self.text[piece.clone()])
                    .collect();
                let value = value.as_str();
                let part = marked
                    .own
                    .strings
                    .iter()
                    .find(|part| part.range.start <= place && place < part.range.end);
                match part.map(|part| self.language.escaped(value, part)) {
                    Some(Some(text)) => {
                        if text != value && !escaped.contains(&site.name) {
                            escaped.push(site.name.clone());
                        }
                        text
                    }
                    Some(None) => {
                        return Err(format!(
                            "what ${} captured, {value:?}, cannot be written into the string \
                             as text - a raw string cannot escape its own quote, a backslash \
                             before its closing quote or a line break on one line, and bytes \
                             hold ASCII only - so the edit would change more than the string's \
                             text: narrow the pattern so that such values do not match",
                            site.name
                        ));
                    }
                    // A comment: written as it is, for the structure check to refuse if it
                    // ends the comment.
                    None => value.to_owned(),
                }
            };
            if !site.in_literal {
                let sequence = site.written.len() > site.name.len() + 1
                    && self.rewrite.text()[site.written.clone()].ends_with("...");
                code.push((
                    out.len()..out.len() + value.len(),
                    sequence,
                    site.name.clone(),
                    i,
                ));
            }
            out.push_str(&value);
            copied = place + marked.markers[i].len();
        }
        gaps.copy(&mut out, &marked.indented, copied..marked.indented.len());
        Ok((out, code))
    }
}

/// The file's layout written between two sites in place of the template's: the stretch of the
/// file it comes from, and what is written.
struct Gap {
    /// The stretches of the file the text copies, whose comments it therefore carries.
    carried: Vec<Range<usize>>,
    text: String,
}

/// The file's layout written in place of the template's: between each site and the one before
/// it, and, as stretches of the template, between a site and an item beside it.
struct Gaps {
    between: Vec<Option<Gap>>,
    items: Vec<(Range<usize>, Gap)>,
}

impl Gaps {
    /// `range` of the template onto `out`, with the file's layout in place of each stretch of it
    /// in `items`.
    fn copy(&self, out: &mut String, template: &str, range: Range<usize>) {
        let mut copied = range.start;
        for (stretch, gap) in &self.items {
            if range.start <= stretch.start && stretch.end <= range.end {
                out.push_str(&template[copied..stretch.start]);
                out.push_str(&gap.text);
                copied = stretch.end;
            }
        }
        out.push_str(&template[copied..range.end]);
    }
}

/// One match's rewrite, as [`render`] writes it.
struct Rendered {
    text: String,
    code: Vec<CodeSite>,
    /// The file's layout between holes, written in the template's place.
    carried: Vec<Range<usize>>,
    /// The names whose values were escaped to stay text in a string.
    escaped: Vec<String>,
}

/// Where a code site was written in a rewrite, whether it is a sequence, the name it writes, and
/// its index in the template's sites.
type CodeSite = (Range<usize>, bool, String, usize);

/// `template` with each of `wraps` put in its brackets.
fn wrapped(template: &str, mut wraps: Vec<Wrap<'_>>) -> String {
    wraps.sort_unstable_by_key(|(span, _, _)| span.start);
    wraps.dedup_by_key(|(span, _, _)| span.start);
    let mut out = String::with_capacity(template.len() + 2 * wraps.len());
    let mut copied = 0;
    // At one offset, closings come before openings, so that stretches side by side stay apart;
    // of two closings the inner, which started later, comes first, and of two openings the
    // outer, which ends later.
    let mut cuts: Vec<(usize, bool, std::cmp::Reverse<usize>, &str)> = Vec::new();
    for (span, open, close) in &wraps {
        cuts.push((span.start, true, std::cmp::Reverse(span.end), open));
        cuts.push((span.end, false, std::cmp::Reverse(span.start), close));
    }
    cuts.sort_by_key(|&(at, opening, order, _)| (at, opening, order));
    for (at, _, _, bracket) in cuts {
        out.push_str(&template[copied..at]);
        out.push_str(bracket);
        copied = at;
    }
    out.push_str(&template[copied..]);
    out
}

/// A stretch of a template to put in brackets, and the brackets' opening and closing.
type Wrap<'a> = (Range<usize>, &'a str, &'a str);

/// Whether every line break in `text` continues a line, the language's `continuation` before it,
/// so that `text` stays within one logical line.
fn one_logical_line(text: &str, continuation: Option<char>) -> bool {
    let bytes = text.as_bytes();
    // Each line break, `\r\n`, `\n` or a lone `\r`, by where it starts.
    (0..bytes.len())
        .filter(|&at| match bytes[at] {
            b'\n' => at == 0 || bytes[at - 1] != b'\r',
            b'\r' => true,
            _ => false,
        })
        .all(|at| continuation.is_some_and(|c| text[..at].ends_with(c)))
}

/// Whether `layout`, the whitespace and comments between two code tokens, stays within one
/// logical line, every line break continued, with no comment in it: a comment's line break ends
/// it whatever stands before the break.
fn continued_layout(language: &dyn FrontEnd, layout: &str) -> bool {
    one_logical_line(layout, language.editing().line_continuation)
        && language.lex(layout).comments.is_empty()
}

/// The code tokens of `text` without a continuation of a line, which a lexer given a stretch
/// ending in one reads as a token of its own, and without the empty token it gives a stretch
/// ending inside an open bracket.
fn layout_free_tokens<'a>(language: &dyn FrontEnd, text: &'a str) -> Vec<&'a str> {
    let continuation = language.editing().line_continuation;
    language
        .code_tokens(text)
        .into_iter()
        .filter(|token| {
            !token.is_empty() && !continuation.is_some_and(|c| token.trim_start().starts_with(c))
        })
        .collect()
}

/// `file` rewritten to hold `template`'s code tokens, keeping as much of its layout as they
/// allow, with the stretches of `file` copied.  The tokens both share, found as their longest
/// common run, keep the file's layout between them.  Where tokens differ, the file's layout at
/// either end of what differs is kept where it breaks the line, and spacing within a line beside
/// a changed token is the template's, which wrote it; where as many differ on each side they are
/// paired one for one, so a line break between two of them stays too.
///
/// A line break of the file's is kept only where it is safe where it is written: inside a
/// bracket, `depth` being how many stand open at the stretch's start, or continued by a
/// backslash with no comment before it.  The layout just inside a bracket the stretch closes
/// first, or opens last, is that bracket's edge, carried with it by `layout::carry`, so it is the
/// template's here.  `code_around` says whether code stands just before the stretch and just after
/// it, as a hole does, where the match's start or end does not: a line break the deleted tokens
/// leave stays only where code follows it.  Brackets the template adds, drops or changes are
/// compared as any token is:
/// whether a line break is safe is judged by the template's brackets, where it is written.
/// `None` where there are too many tokens to compare.
fn diffed(
    language: &dyn FrontEnd,
    file: &str,
    template: &str,
    depth: usize,
    code_around: (bool, bool),
) -> Option<(String, Vec<Range<usize>>)> {
    let (code_before, code_after) = code_around;
    let (ours, theirs) = (
        layout_free_tokens(language, file),
        layout_free_tokens(language, template),
    );
    let bracket = |token: &str| matches!(token, "(" | "[" | "{" | ")" | "]" | "}");
    let (n, m) = (ours.len(), theirs.len());
    if n.saturating_mul(m) > MOST_COMPARED {
        return None;
    }
    let matched = common_run(&ours, &theirs);
    let (file_spaces, template_spaces) = (spaces(file, &ours), spaces(template, &theirs));
    // How many brackets stand open before each slot of the template.
    let mut open = Vec::with_capacity(m + 1);
    let mut level = depth;
    open.push(level);
    for token in &theirs {
        match *token {
            "(" | "[" | "{" => level += 1,
            ")" | "]" | "}" => level = level.saturating_sub(1),
            _ => {}
        }
        open.push(level);
    }
    let first_bracket = theirs.iter().position(|t| bracket(t));
    let last_bracket = theirs.iter().rposition(|t| bracket(t));
    let edge = |k: usize| {
        first_bracket.is_some_and(|b| b == k && matches!(theirs[k], ")" | "]" | "}"))
            || last_bracket.is_some_and(|b| b + 1 == k && matches!(theirs[b], "(" | "[" | "{"))
    };
    // Whether the file's layout in `slot` breaks the line, and whether it may stand at
    // template slot `k`.
    let breaks = |slot: usize| file[file_spaces[slot].clone()].contains(['\n', '\r']);
    let fits = |slot: usize, k: usize| {
        let layout = &file[file_spaces[slot].clone()];
        // Layout just inside one of the file's brackets is that bracket's edge: it goes only
        // where the template keeps that bracket beside the slot, else it is carried with it.
        let after_opening = slot > 0
            && matches!(ours[slot - 1], "(" | "[" | "{")
            && (k == 0 || matched[k - 1] != Some(slot - 1));
        let before_closing = slot < n
            && matches!(ours[slot], ")" | "]" | "}")
            && (k == m || matched[k] != Some(slot));
        !after_opening
            && !before_closing
            && (!breaks(slot) || open[k] > 0 || continued_layout(language, layout))
    };
    let mut out = String::with_capacity(file.len().max(template.len()));
    let mut copied = Vec::new();
    let mut region_start = 0;
    for k in 0..=m {
        let kept_before = (0..k).rev().find_map(|j| matched[j]);
        let kept_after = (k..m).find_map(|j| matched[j]);
        let (lo, hi) = (kept_before.map_or(0, |i| i + 1), kept_after.unwrap_or(n));
        let first = k == 0 || matched[k - 1].is_some();
        let last = k == m || matched[k].is_some();
        if first {
            region_start = k;
        }
        let chosen = if edge(k) {
            None
        } else if first && last && lo == hi {
            // Between two tokens both keep, next to each other in the file, or at an end.
            Some(lo)
        } else {
            let template_end = (k..=m)
                .find(|&j| j == m || matched[j].is_some())
                .unwrap_or(m);
            if hi - lo == template_end - region_start {
                // As many on each side: paired one for one.
                Some(lo + (k - region_start)).filter(|&slot| breaks(slot))
            } else if first && last {
                // Only deleted: a line break stays where code still follows it, kept or beyond
                // the stretch, or precedes it from the other side; one left with no code after
                // it would dangle.
                let after = kept_after.is_some() || code_after;
                let before = kept_before.is_some() || code_before;
                if breaks(lo) && (after || breaks(hi)) {
                    Some(lo)
                } else if breaks(hi) && before && hi < n {
                    Some(hi)
                } else {
                    None
                }
            } else if lo == hi {
                // Only inserted: the file's one slot goes before what is inserted, unless the
                // token kept after it closes a bracket, whose layout it is.
                let closes = theirs
                    .get(template_end)
                    .is_some_and(|t| matches!(*t, ")" | "]" | "}"));
                Some(lo).filter(|&slot| breaks(slot) && if closes { last } else { first })
            } else if first {
                Some(lo).filter(|&slot| breaks(slot))
            } else if last {
                Some(hi).filter(|&slot| breaks(slot))
            } else {
                None
            }
        };
        match chosen.filter(|&slot| fits(slot, k)) {
            Some(slot) => {
                out.push_str(&file[file_spaces[slot].clone()]);
                copied.push(file_spaces[slot].clone());
            }
            None => out.push_str(&template[template_spaces[k].clone()]),
        }
        if let Some(token) = theirs.get(k) {
            out.push_str(token);
        }
    }
    copied.retain(|range| !range.is_empty());
    Some((out, copied))
}

/// The most tokens [`diffed`] compares, as the product of a stretch's tokens in the file and in
/// the template, which is the size of its table: a stretch between holes holds a few tokens, and
/// the bound keeps the table small whatever a match holds at its edges.  A longer stretch takes
/// the template's layout.
const MOST_COMPARED: usize = 4096;

/// For each of `theirs`, the one of `ours` it is paired with in their longest common run of
/// equal tokens, if any.
fn common_run(ours: &[&str], theirs: &[&str]) -> Vec<Option<usize>> {
    let (n, m) = (ours.len(), theirs.len());
    // `table[i][j]` is the run's length from `ours[i..]` and `theirs[j..]`.
    let mut table = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if ours[i] == theirs[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let mut matched = vec![None; m];
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if ours[i] == theirs[j] {
            matched[j] = Some(i);
            (i, j) = (i + 1, j + 1);
        } else if table[i + 1][j] >= table[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    matched
}

/// The layout before each of `tokens`, slices of `text`, and after the last.
fn spaces(text: &str, tokens: &[&str]) -> Vec<Range<usize>> {
    let mut at = 0;
    let mut out = Vec::with_capacity(tokens.len() + 1);
    for token in tokens {
        let start = token.as_ptr() as usize - text.as_ptr() as usize;
        out.push(at..start);
        at = start + token.len();
    }
    out.push(at..text.len());
    out
}

/// A stem for site markers that neither the template nor the file contains.
fn marker_stem(template: &str, text: &str) -> String {
    let mut stem = String::from("__quaff_site");
    while template.contains(&stem) || text.contains(&stem) {
        stem.push('_');
    }
    stem
}

/// `marked` with each line after the first indented for a match whose line is indented by
/// `base`, the line's own indentation kept relative to it in `unit`, the indent unit where the
/// match stands ([`local_unit`]), and each line break spelled `ending`, the file's own.  A line
/// that starts inside one of the template's multi-line strings is part of its value and left
/// alone, and so is the line break before it.
fn indent_template(
    language: &dyn FrontEnd,
    marked: &str,
    base: &str,
    ending: &str,
    unit: Option<&str>,
) -> String {
    let own = language.lex(marked);
    let inside = |at: usize| {
        own.multi_line_strings
            .iter()
            .any(|s| s.start < at && at < s.end)
    };
    let mut out = String::with_capacity(marked.len() + base.len() * 4);
    for (i, (start, line)) in lines_with_starts(marked).into_iter().enumerate() {
        let body = line.trim_end_matches(['\n', '\r']);
        let break_after = &line[body.len()..];
        let in_string = inside(start);
        let rest = body.trim_start_matches([' ', '\t']);
        if i == 0 || in_string || rest.is_empty() {
            out.push_str(body);
        } else {
            out.push_str(base);
            out.push_str(&in_unit(
                &body[..body.len() - rest.len()],
                own.indent_unit.as_deref(),
                unit,
            ));
            out.push_str(rest);
        }
        if !break_after.is_empty() {
            // A break inside a string is part of its value.
            out.push_str(if inside(start + body.len()) {
                break_after
            } else {
                ending
            });
        }
    }
    out
}

/// The file's own line ending where a match at `offset` stands, as `$^` writes it in a textual
/// replace: the one ending the match's line, the last before it where that line has none, or LF.
fn line_ending(text: &str, offset: usize) -> &'static str {
    let ending_at = |i: usize| -> &'static str {
        match text.as_bytes()[i] {
            b'\r' if text.as_bytes().get(i + 1) == Some(&b'\n') => "\r\n",
            b'\r' => "\r",
            _ => "\n",
        }
    };
    if let Some(i) = text[offset..].find(['\n', '\r']) {
        return ending_at(offset + i);
    }
    match text[..offset].rfind(['\n', '\r']) {
        // The LF of a CRLF is found last; the ending it closes starts at its CR.
        Some(i) if text.as_bytes()[i] == b'\n' && i > 0 && text.as_bytes()[i - 1] == b'\r' => {
            "\r\n"
        }
        Some(i) => ending_at(i),
        None => "\n",
    }
}

/// `leading`, a template line's indentation in the template's unit `from`, written in the file's
/// unit `to`: each whole level converted, anything left over kept.  Left as it is when either
/// unit is unknown.
fn in_unit(leading: &str, from: Option<&str>, to: Option<&str>) -> String {
    let (Some(from), Some(to)) = (from, to) else {
        return leading.to_owned();
    };
    let mut levels = 0;
    let mut rest = leading;
    while let Some(after) = rest.strip_prefix(from) {
        levels += 1;
        rest = after;
    }
    format!("{}{rest}", to.repeat(levels))
}

/// The code `range` of `text` captured, moved to a line indented by `base`.  Only code that
/// starts a logical line - a statement, or a run of them - has a depth: each later line indented
/// at least as far as its first is shifted by the change, unless it starts inside a multi-line
/// string, whose value it is part of, or inside a bracket that opened before the capture.  Any
/// other capture continues a line, inside a bracket or after a backslash, so its indentation
/// says nothing of depth and it is written back as it was: a call's arguments one to a line, or
/// a value on the line after `x = \`, keep their layout wherever the rewrite puts them.
fn moved(text: &str, range: &Range<usize>, base: &str, lexed: &Lexed) -> String {
    let value = &text[range.clone()];
    // Only code that starts a logical line has a depth to move to: a value continued from the
    // line before, inside a bracket or after a backslash, keeps its lines as written.  Comments a
    // block's statements took with them ([`leading_comments`]) come before that line, at its
    // depth.
    let code = past_comments(text, lexed, range).start;
    if !value.contains(['\n', '\r']) || lexed.logical_starts.binary_search(&code).is_err() {
        return value.to_owned();
    }
    let old = line_indent(text, code);
    let mut out = String::with_capacity(value.len());
    for (i, (start, line)) in lines_with_starts(value).into_iter().enumerate() {
        let at = range.start + start;
        let in_string = lexed
            .multi_line_strings
            .iter()
            .any(|s| s.start < at && at < s.end);
        let continues = lexed
            .brackets
            .iter()
            .take_while(|b| b.open < range.start)
            .any(|b| at <= b.close);
        match line.strip_prefix(old.as_str()) {
            Some(rest) if i > 0 && !in_string && !continues => {
                out.push_str(base);
                out.push_str(rest);
            }
            _ => out.push_str(line),
        }
    }
    out
}

/// Back from `at` in `text`, no further than `floor`, over whitespace, comments and the
/// language's `continuation` continuing a line: where the code before them ends.
fn back_over_layout(
    text: &str,
    floor: usize,
    at: usize,
    comments: &[Range<usize>],
    continuation: Option<char>,
) -> usize {
    let mut at = at;
    loop {
        at = floor + text[floor..at].trim_end().len();
        if let Some(comment) = comments.iter().find(|comment| comment.end == at) {
            at = comment.start;
            continue;
        }
        // A continuation is layout too: one the trim stopped at, with a line break after it.
        let continued = continuation.filter(|&c| {
            text[floor..at].ends_with(c) && matches!(text.as_bytes().get(at), Some(b'\n' | b'\r'))
        });
        match continued {
            Some(c) => at -= c.len_utf8(),
            None => return at,
        }
    }
}

/// The indent unit where `range`, a match, stands in `text`, lexed as `lexed`: what every level
/// of the template's indentation becomes there.  Python lets each block indent its own way, so
/// the unit is read where the match is rather than from the file's first block: the step from
/// the match's first line to the first deeper line of its own, where it holds a block; failing
/// that, the step from the header of the block it stands in to it; failing both, the file's
/// unit.  So a block the file indents by three spaces, or by spaces in a file whose first block
/// is indented by tabs, is written back as the file has it.  One unit serves every level, so a
/// block the template wraps round a match that holds a block of its own takes that block's step,
/// not the step of the block around the match.
fn local_unit(text: &str, lexed: &Lexed, range: &Range<usize>) -> Option<String> {
    let line_of = |at: usize| line_indent(text, at);
    // Depth is the logical line's: a header continued over lines indents from its first.
    let first = lexed
        .logical_starts
        .partition_point(|&at| at <= range.start);
    let base = first.checked_sub(1).map_or_else(
        || line_of(range.start),
        |at| line_of(lexed.logical_starts[at]),
    );
    let inside = lexed
        .logical_starts
        .partition_point(|&at| at <= range.start);
    let own = lexed.logical_starts[inside..]
        .iter()
        .take_while(|&&at| at < range.end)
        .map(|&at| line_of(at))
        .find(|indent| indent.len() > base.len() && indent.starts_with(&base))
        .map(|indent| indent[base.len()..].to_owned());
    if own.is_some() {
        return own;
    }
    let before = first.saturating_sub(1);
    let enclosing = lexed.logical_starts[..before]
        .iter()
        .rev()
        .map(|&at| line_of(at))
        .find(|indent| indent.len() < base.len())
        .filter(|indent| base.starts_with(indent.as_str()))
        .map(|indent| base[indent.len()..].to_owned());
    enclosing.or_else(|| lexed.indent_unit.clone())
}

/// The whitespace the line holding `offset` starts with.
fn line_indent(text: &str, offset: usize) -> String {
    let start = text[..offset].rfind(['\n', '\r']).map_or(0, |i| i + 1);
    text[start..]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect()
}

/// `text` split into lines with each one's offset, every line keeping its own line ending.
fn lines_with_starts(text: &str) -> Vec<(usize, &str)> {
    let mut lines = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let end = match bytes[i] {
            b'\r' if bytes.get(i + 1) == Some(&b'\n') => Some(i + 2),
            b'\r' | b'\n' => Some(i + 1),
            _ => None,
        };
        if let Some(end) = end {
            lines.push((start, &text[start..end]));
            start = end;
            i = end;
        } else {
            i += 1;
        }
    }
    if start < text.len() {
        lines.push((start, &text[start..]));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::layout::ignored_by_matcher;
    use super::*;
    use crate::languages::{PYTHON, UNLAID};

    /// `text` with `pattern` replaced by `with`, and what was questioned, or why it was refused.
    fn edited(pattern: &str, with: &str, text: &str) -> Result<Option<Edited>, String> {
        edited_in(PYTHON, pattern, with, text)
    }

    /// As [`edited`], in `language`.
    fn edited_in(
        language: &dyn FrontEnd,
        pattern: &str,
        with: &str,
        text: &str,
    ) -> Result<Option<Edited>, String> {
        let pattern = language
            .compile_pattern(pattern)
            .expect("the pattern compiles");
        let rewrite = language
            .compile_rewrite(with, &pattern)
            .expect("the rewrite compiles");
        // As a run does: once the rewrite is compiled.
        let pattern = name_every_hole(&pattern);
        let edited = replace(language, text, &pattern, None, &rewrite)
            .expect("the text parses")
            .outcome
            .map_err(|refused| {
                format!("{}:{}: {}", refused.at.line, refused.at.column, refused.why)
            })?;
        if let Some(edited) = &edited {
            // What it says it wrote over is all that changed: the text as it was, with each
            // stretch written over, is the new text.
            let mut rebuilt = String::new();
            let mut copied = 0;
            for (was, now) in &edited.over {
                rebuilt.push_str(&text[copied..was.start]);
                rebuilt.push_str(&edited.text[now.clone()]);
                copied = was.end;
            }
            rebuilt.push_str(&text[copied..]);
            assert_eq!(
                rebuilt, edited.text,
                "where the rewrite says it wrote, {:?}",
                edited.over
            );
        }
        Ok(edited)
    }

    /// `text` with `pattern` replaced by `with`, or why it was refused.
    fn replaced(pattern: &str, with: &str, text: &str) -> Result<Option<String>, String> {
        edited(pattern, with, text).map(|edited| edited.map(|edited| edited.text))
    }

    #[test]
    fn a_name_that_captured_nothing_writes_nothing_and_takes_its_separator() {
        let text = "f()\nf(1)\nf(1, 2)\n";
        assert_eq!(
            replaced("f($~a...)", "g(0, $a...)", text)
                .unwrap()
                .as_deref(),
            Some("g(0)\ng(0, 1)\ng(0, 1, 2)\n")
        );
        assert_eq!(
            replaced("f($~a...)", "g($a..., 0)", text)
                .unwrap()
                .as_deref(),
            Some("g(0)\ng(1, 0)\ng(1, 2, 0)\n")
        );
        assert_eq!(
            replaced("f($~x, $~y)", "g($y, $x)", text)
                .unwrap()
                .as_deref(),
            Some("g()\ng(1)\ng(2, 1)\n")
        );
        // Items side by side that captured nothing go together, with the separators they need.
        assert_eq!(
            replaced("g($~a, $~b, \"c\")", "h($a, $b, \"c\")", "g(\"c\")\n")
                .unwrap()
                .as_deref(),
            Some("h(\"c\")\n")
        );
        assert_eq!(
            replaced("g($~a, $~b, \"c\")", "h(\"c\", $a, $b)", "g(\"c\")\n")
                .unwrap()
                .as_deref(),
            Some("h(\"c\")\n")
        );
        // A class's brackets that hold nothing are left out, as Python leaves them out.
        assert_eq!(
            replaced(
                "class $c($~b...): $body...",
                "class $c($b...): $body...",
                "class C: pass\nclass D(B): pass\n"
            )
            .unwrap()
            .as_deref(),
            Some("class C: pass\nclass D(B): pass\n")
        );
        // In a string it writes nothing, and the string keeps the rest.
        assert_eq!(
            replaced("f($~a...)", "print(\"args: [$a]\")", "f()\n")
                .unwrap()
                .as_deref(),
            Some("print(\"args: []\")\n")
        );
    }

    #[test]
    fn a_name_that_captured_nothing_leaves_what_stays_as_the_code_has_it() {
        // Every base gone, the brackets go too.
        assert_eq!(
            replaced(
                "class $c($~a, $~b): $body...",
                "class $c($a, $b): $body...",
                "class C: pass\n"
            )
            .unwrap()
            .as_deref(),
            Some("class C: pass\n")
        );
        // No space is left where a name stood alone.
        assert_eq!(
            replaced("return $~v", "return $v", "def f():\n    return\n")
                .unwrap()
                .as_deref(),
            Some("def f():\n    return\n")
        );
        // Nor a comma after a divider, which stays.
        assert_eq!(
            replaced(
                "def $f(a, /, $~b): $body...",
                "def $f(a, /, $b): $body...",
                "def h(a, /): pass\n"
            )
            .unwrap()
            .as_deref(),
            Some("def h(a, /): pass\n")
        );
    }

    #[test]
    fn a_block_s_opening_comments_go_with_its_statements_and_its_header() {
        let with = "class $c($~b...):\n    $body...";
        let base = "class $c($b..., Base):\n    $body...";
        // On lines of their own, with the statements; on the header's line, with the header.
        assert_eq!(
            ok(
                with,
                base,
                "class C:  # head\n    # one\n\n    # two\n    x = 1\n"
            ),
            "class C(Base):  # head\n    # one\n\n    # two\n    x = 1\n"
        );
        // At any depth.
        assert_eq!(
            ok(
                with,
                base,
                "def f():\n    class C:\n        # lead\n        pass\n"
            ),
            "def f():\n    class C(Base):\n        # lead\n        pass\n"
        );
        assert_eq!(
            ok(
                "def $f($~p...):\n    $body...",
                "def $f($p...):\n    $body...",
                "def legacy():  # noqa: C901\n    return 1\n"
            ),
            "def legacy():  # noqa: C901\n    return 1\n"
        );
        // Brackets the file wrote empty stay; blank lines opening the block stay.
        assert_eq!(
            ok(
                with,
                "class $c($b...):\n    $body...",
                "class A():\n\n    x = 1\n"
            ),
            "class A():\n\n    x = 1\n"
        );
        // A comment inside them is layout, and stays with them.
        assert_eq!(
            ok(
                with,
                "class $c($b...):\n    $body...",
                "class A(  # c\n):\n    x = 1\n"
            ),
            "class A(  # c\n):\n    x = 1\n"
        );
        // Moved to another depth, comments and all.
        assert_eq!(
            ok(
                "if __name__ == \"__main__\":\n    $body...",
                "$body...",
                "x = 1\nif __name__ == \"__main__\":\n    # go\n    if x:\n        main()\n"
            ),
            "x = 1\n# go\nif x:\n    main()\n"
        );
        // Written on the header's line, the block leaves no line for the header's comment.
        assert!(
            replaced(
                "class $c($~b...): $body...",
                "class $c($b...): $body...",
                "class C:  # head\n    pass\n"
            )
            .unwrap_err()
            .contains("the comment \"# head\" is in the match but in no capture")
        );
    }

    #[test]
    fn a_sequence_writes_back_the_divider_it_took() {
        let text = "def h(*, a): pass\ndef k(a, /): pass\ndef m(): pass\n";
        assert_eq!(
            replaced("def $f($~p...): $b...", "def $f($p..., z=1): $b...", text)
                .unwrap()
                .as_deref(),
            Some("def h(*, a, z=1): pass\ndef k(a, /, z=1): pass\ndef m(z=1): pass\n")
        );
    }

    /// What replacing `pattern` by `with` in `text` wrote and questioned, where it was not refused.
    fn written(pattern: &str, with: &str, text: &str) -> Edited {
        edited(pattern, with, text)
            .unwrap_or_else(|why| panic!("{why}"))
            .expect("something matched")
    }

    fn ok(pattern: &str, with: &str, text: &str) -> String {
        replaced(pattern, with, text)
            .unwrap_or_else(|why| panic!("{why}"))
            .expect("something matched")
    }

    /// `text` with every match of `pattern` deleted, by a rewrite with no code.
    fn deleted(pattern: &str, text: &str) -> String {
        ok(pattern, "", text)
    }

    #[test]
    fn a_statement_alone_on_its_line_takes_the_line_and_its_comment() {
        assert_eq!(
            deleted(
                "print($x)",
                "import os\nprint(1)  # noqa\nx = 2\nif x:\n    print(x)\n    y = 3\n"
            ),
            "import os\nx = 2\nif x:\n    y = 3\n"
        );
        // Its own line ending, whatever it is; the line around it is left as it was.
        assert_eq!(
            deleted("import os", "a()\nimport os\r\nimport sys\r\n"),
            "a()\nimport sys\r\n"
        );
    }

    #[test]
    fn everything_inside_a_deleted_node_goes_with_it_but_not_the_comments_around_it() {
        assert_eq!(
            deleted(
                "if $c:\n    $b...\nelse:\n    $e...",
                "# above\nif x:  # head\n    a()\n    # inner\nelse:\n    b()  # tail\n# below\nz()\n"
            ),
            "# above\n# below\nz()\n"
        );
    }

    #[test]
    fn a_deleted_block_takes_the_comments_indented_into_it_after_its_last_line() {
        assert_eq!(
            deleted(
                "if $c:\n    $b...",
                "if x:\n    a()\n\n    # trailing\nz()\n"
            ),
            "z()\n"
        );
        // One at the block's own depth or less is not the block's.
        assert_eq!(
            deleted("if $c:\n    $b...", "if x:\n    a()\n# keep\nz()\n"),
            "# keep\nz()\n"
        );
    }

    #[test]
    fn a_deletion_with_blank_lines_either_side_takes_those_after_it() {
        let text = "def f():\n    pass\n\n\ndef g():\n    pass\n\n\ndef h():\n    pass\n";
        assert_eq!(
            deleted("def g():\n    pass", text),
            "def f():\n    pass\n\n\ndef h():\n    pass\n"
        );
        // At the start of the file, or its end, the blank lines at that edge go too.
        assert_eq!(
            deleted("def f():\n    pass", text),
            "def g():\n    pass\n\n\ndef h():\n    pass\n"
        );
        assert_eq!(
            deleted("def h():\n    pass", text),
            "def f():\n    pass\n\n\ndef g():\n    pass\n"
        );
        // Between code, the wider gap is left: a class's last method leaves the class's two.
        assert_eq!(
            deleted(
                "def g(self):\n    pass",
                "class A:\n    def f(self):\n        pass\n\n    def g(self):\n        pass\n\n\nx = 1\n"
            ),
            "class A:\n    def f(self):\n        pass\n\n\nx = 1\n"
        );
        // With blank lines on one side only, they stay.
        assert_eq!(deleted("b()", "a()\n\nb()\nc()\n"), "a()\n\nc()\n");
    }

    #[test]
    fn a_deletion_at_a_blocks_edge_takes_the_blank_lines_on_its_inner_side() {
        // The first statement takes the blank lines after it, which would open the block.
        assert_eq!(
            deleted("x = 1", "def f():\n    x = 1\n\n    y = 2\n"),
            "def f():\n    y = 2\n"
        );
        // The last takes those before it, and leaves those after, which part the block from
        // what follows.
        assert_eq!(
            deleted("x = 1", "def f():\n    a = 0\n\n    x = 1\n\n\nz = 3\n"),
            "def f():\n    a = 0\n\n\nz = 3\n"
        );
        assert_eq!(
            deleted("x = 1", "if c:\n    a = 0\n\n    x = 1\nelse:\n    b = 1\n"),
            "if c:\n    a = 0\nelse:\n    b = 1\n"
        );
        // A run of statements is judged by its first and its last.
        assert_eq!(
            deleted(
                "x = 1\ny = 2",
                "def f():\n    x = 1\n    y = 2\n\n    z = 3\n"
            ),
            "def f():\n    z = 3\n"
        );
        // A comment at the block's edge is the edge, so the rule between code stands.
        assert_eq!(
            deleted("x = 1", "def f():\n    # why\n    x = 1\n\n    y = 2\n"),
            "def f():\n    # why\n\n    y = 2\n"
        );
        // A line of a string that starts as a comment would is the string's, and no edge: the
        // match starts its block, so it takes the blank lines after it.
        assert_eq!(
            deleted(
                "y = 1",
                "def f(a=\"\"\"\n    # x\"\"\"):\n\n    y = 1\n\n\n    z = 2\n"
            ),
            "def f(a=\"\"\"\n    # x\"\"\"):\n\n    z = 2\n"
        );
        // A comment indented less than the match is outside the block, so is no edge of it.
        assert_eq!(
            deleted(
                "x = 1",
                "def f():\n    a = 0\n\n    x = 1\n# end of f\nz = 2\n"
            ),
            "def f():\n    a = 0\n# end of f\nz = 2\n"
        );
        // Inside the block, the rule between code stands.
        assert_eq!(
            deleted("x = 1", "def f():\n    a = 0\n\n    x = 1\n\n    y = 2\n"),
            "def f():\n    a = 0\n\n    y = 2\n"
        );
    }

    #[test]
    fn a_decorator_takes_its_line() {
        assert_eq!(
            deleted(
                "@retry($n)",
                "class A:\n    @retry(3)  # why\n    @cache\n    def f(self):\n        pass\n"
            ),
            "class A:\n    @cache\n    def f(self):\n        pass\n"
        );
    }

    #[test]
    fn a_statement_sharing_its_line_takes_its_semicolon() {
        assert_eq!(deleted("a = 1", "a = 1; b = 2\n"), "b = 2\n");
        // The comment stays with the line, which stays.
        assert_eq!(deleted("b = 2", "a = 1; b = 2  # why\n"), "a = 1  # why\n");
        // Every statement on a line deleted takes the line, indentation and all.
        assert_eq!(
            deleted("$x = $y", "if t:\n    a = 1; b = 2\n    c()\n"),
            "if t:\n    c()\n"
        );
    }

    #[test]
    fn a_list_item_takes_one_comma_and_never_another_nodes() {
        assert_eq!(deleted("debug", "f(a, debug)\n"), "f(a)\n");
        assert_eq!(deleted("debug", "f(debug, a)\n"), "f(a)\n");
        // A comma across a line break, before or after.
        assert_eq!(deleted("debug", "f(a,\n  debug)\n"), "f(a)\n");
        assert_eq!(deleted("debug", "f(debug\n  , a)\n"), "f(a)\n");
        assert_eq!(
            deleted("debug", "f(\n    debug\n    , a)\n"),
            "f(\n    a)\n"
        );
        // A trailing comma stays as the list's layout.
        assert_eq!(deleted("debug", "x = [a, debug,]\n"), "x = [a,]\n");
        // Alone on its line, the item takes the line.
        assert_eq!(
            deleted("debug", "f(\n    a,\n    debug,  # remove\n)\n"),
            "f(\n    a,\n)\n"
        );
        // Runs of items, each taking one.
        assert_eq!(deleted("debug", "f(debug, debug)\n"), "f()\n");
        assert_eq!(deleted("debug", "f(debug, a, debug, debug)\n"), "f(a)\n");
        // With the brackets that only wrap it.
        assert_eq!(deleted("debug", "f(a, (debug))\n"), "f(a)\n");
        // A comma in a comment is no separator, and the comment line stays.
        assert_eq!(
            deleted(
                "\"debug\"",
                "x = [\n    \"a\",\n    # \"b\",\n    \"debug\"]\n"
            ),
            "x = [\n    \"a\",\n    # \"b\",\n    ]\n"
        );
        // A last line with no line break, ending in a character of more than one byte.
        assert_eq!(deleted("$x = $y", "a()\nx = caf\u{e9}"), "a()\n");
        // A tuple left with one item stays a tuple.
        assert_eq!(deleted("\"skip\"", "x = [(t, \"skip\")]\n"), "x = [(t,)]\n");
        assert_eq!(deleted("\"skip\"", "x = [(\"skip\", t)]\n"), "x = [(t,)]\n");
        assert_eq!(deleted("b", "x = a, b\nd[a, b]\n"), "x = a,\nd[a,]\n");
        assert_eq!(
            deleted("b", "x = (\n    a,\n    b\n)\n"),
            "x = (\n    a,\n)\n"
        );
        assert_eq!(
            deleted("a", "x = (\n    a,\n    b\n)\n"),
            "x = (\n    b,\n)\n"
        );
        assert_eq!(deleted("b", "x = (a, b, c)\n"), "x = (a, c)\n");
        // A list left with one item is still a list, so it needs no comma.
        assert_eq!(deleted("b", "x = [a, b]\n"), "x = [a]\n");
        // Anywhere but a statement or an item, a match that takes nothing is refused, since what
        // is left may parse and mean something else.
        for text in [
            "x = debug + a\n",
            "x = a - debug\n",
            "f(debug * args)\n",
            "x = not debug\n",
            "x = a and debug or b\n",
            "x = a < debug\n",
            "x = debug(1)\n",
            "x = debug[0]\n",
            "x = a[1:debug]\n",
            "x = {debug}\n",
            "def f():\n    return debug\n",
            "def f():\n    yield debug\n",
            "try:\n    pass\nexcept E:\n    raise debug\n",
        ] {
            let refused = replaced("debug", "", text).unwrap_err();
            assert!(
                refused.contains("mean something else"),
                "{text:?}: {refused}"
            );
        }
        // An item, the only one, simply goes.
        assert_eq!(
            deleted(
                "debug",
                "f(debug)\nx = [debug]\nclass A(debug):\n    pass\n"
            ),
            "f()\nx = []\nclass A():\n    pass\n"
        );
        // A comma the parent does not hold is never taken: this one is the call's, not the sum's,
        // so the match takes nothing, and is refused.  Taking the comma would have left
        // `g(a + c)`, which parses.
        assert!(
            replaced("b", "", "g(a + b, c)\n")
                .unwrap_err()
                .contains("mean something else")
        );
    }

    #[test]
    fn a_comment_rewrite_stands_in_place_of_the_code() {
        assert_eq!(
            ok(
                "print($x)",
                "# print($x)",
                "def f():\n    print(x)  # why\n    return\n"
            ),
            "def f():\n    # print(x)  # why\n    return\n"
        );
        assert_eq!(
            ok("debug", "# debug", "f(\n    a,\n    debug,\n)\n"),
            "f(\n    a,\n    # debug\n)\n"
        );
        // It takes no comma from another line, which would join it to that line.
        assert_eq!(
            ok("debug", "# debug", "f(\n    a,\n    debug\n)\n"),
            "f(\n    a,\n    # debug\n)\n"
        );
        // Where code follows on the line, the comment would swallow it.
        let refused = replaced("print($x)", "# print($x)", "print(x); y = 1\n").unwrap_err();
        assert!(
            refused.starts_with("1:1: the rewrite is a comment"),
            "{refused}"
        );
    }

    #[test]
    fn captures_are_written_back_and_the_rest_comes_from_the_template() {
        assert_eq!(
            ok("f($a, $b)", "g($b, $a)", "x = f(1, two)\n"),
            "x = g(two, 1)\n"
        );
    }

    #[test]
    fn nothing_matched_changes_nothing() {
        assert_eq!(replaced("f($a)", "g($a)", "h(1)\n"), Ok(None));
    }

    #[test]
    fn a_sequence_writes_back_its_stretch_with_what_stands_between() {
        assert_eq!(
            ok(
                "log($msg, $args...)",
                "logger.info($msg, $args...)",
                "log(\"x=%s y=%s\", x,  # the old one\n    y)\n"
            ),
            "logger.info(\"x=%s y=%s\", x,  # the old one\n    y)\n"
        );
    }

    #[test]
    fn a_capture_takes_the_brackets_that_only_wrap_it() {
        let text = "data = (\n    # header\n    b\"PK\"\n    + size\n)\n";
        let done = written("$x = $y", "$x = $y", text);
        assert_eq!((done.text.as_str(), done.questioned.len()), (text, 0));
        // So it keeps its meaning where the rewrite writes it, with nothing to question.
        let done = written("f($a)", "$a * 2", "y = f((x + 1))\n");
        assert_eq!(done.text, "y = (x + 1) * 2\n");
        assert_eq!(done.questioned, []);
        assert_eq!(
            ok("$f($x)", "$f($x)", "(lambda y: y)(2)\n"),
            "(lambda y: y)(2)\n"
        );
        // A call's own brackets are the call's, not a wrapping of its argument.
        assert_eq!(ok("f($a)", "g($a)", "f(x)\n"), "g(x)\n");
    }

    #[test]
    fn a_sequence_ending_in_wrapping_brackets_takes_both() {
        let text = "self.assertEqual(f(x), (name == '_'))\n";
        assert_eq!(
            ok(
                "self.assertEqual($args...)",
                "self.assertEqual($args...)",
                text
            ),
            text
        );
        let text = "self.assertEqual((a), b)\n";
        assert_eq!(
            ok("self.assertEqual($args...)", "check($args...)", text),
            "check((a), b)\n"
        );
    }

    #[test]
    fn a_name_interpolates_into_a_string_and_a_comment() {
        assert_eq!(
            ok(
                "def $f(): $body...",
                "def $f():  # was $f\n    \"\"\"TODO: document $f.\"\"\"\n    $body...",
                "def go():\n    run()\n"
            ),
            "def go():  # was go\n    \"\"\"TODO: document go.\"\"\"\n    run()\n"
        );
    }

    #[test]
    fn a_later_template_line_takes_the_matchs_indentation_in_the_files_unit() {
        // The file indents by two; the template by four.
        let text = "if x:\n  f(a)\n";
        assert_eq!(
            ok("f($a)", "if $a:\n    g()", text),
            "if x:\n  if a:\n    g()\n"
        );
    }

    #[test]
    fn captured_code_moved_to_another_depth_is_re_indented() {
        let text = "if c:\n    with x:\n        a()\n        b()\n";
        // Unwrapping the `with` moves its body one level out.
        assert_eq!(
            ok("with $m:\n    $body...", "$body...", text),
            "if c:\n    a()\n    b()\n"
        );
    }

    #[test]
    fn a_line_inside_a_multi_line_string_is_never_re_indented() {
        let text = "if c:\n    with x:\n        s = '''a\n  b'''\n        t()\n";
        assert_eq!(
            ok("with $m:\n    $body...", "$body...", text),
            "if c:\n    s = '''a\n  b'''\n    t()\n"
        );
    }

    #[test]
    fn a_trailing_comma_inside_the_match_is_kept() {
        assert_eq!(
            ok("f($a, $b)", "g($a, $b)", "f(\n    x,\n    y,\n)\n"),
            "g(\n    x,\n    y,\n)\n"
        );
        // And left alone where the rewrite already has one, or where there was none.
        assert_eq!(ok("f($a, $b)", "g($a, $b,)", "f(x, y,)\n"), "g(x, y,)\n");
        assert_eq!(ok("f($a, $b)", "g($a, $b)", "f(x, y)\n"), "g(x, y)\n");
    }

    #[test]
    fn a_trailing_comma_is_carried_to_the_bracket_holding_the_same_holes() {
        assert_eq!(
            ok("f($a, g($b))", "h($a, k($b))", "r = f(x, g(\n    y,\n))\n"),
            "r = h(x, k(\n    y,\n))\n"
        );
        // In any order, the layout between the places staying too.
        assert_eq!(
            ok("f($a, $b)", "f($b, $a)", "f(\n    x,\n    y,\n)\n"),
            "f(\n    y,\n    x,\n)\n"
        );
        // A hole the rewrite drops is not counted, so the call still holds what it did.
        assert_eq!(
            ok("f($a, $b)", "f($a)", "f(\n    x,\n    y,\n)\n"),
            "f(\n    x,\n)\n"
        );
        // Brackets holding no hole correspond by their order.
        assert_eq!(
            ok("f($a, [1, 2])", "g([1, 2], $a)", "f(x, [1, 2,])\n"),
            "g([1, 2,], x)\n"
        );
        // A bracket a capture wrote back is the capture's, written back as it was.
        assert_eq!(
            ok(
                "return $x",
                "return wrap($x)",
                "def f():\n    return foo(a, b,)\n"
            ),
            "def f():\n    return wrap(foo(a, b,))\n"
        );
        // Before a comment the template ends its last line with, not after it.
        assert_eq!(
            ok("f($a)", "g(\n    $a  # last\n)", "f(\n    x,\n)\n"),
            "g(\n    x,  # last\n)\n"
        );
        // A bracket the rewrite leaves empty has nothing for a comma to trail.
        assert_eq!(ok("f(1, 2)", "g()", "f(1, 2,)\n"), "g()\n");
    }

    #[test]
    fn a_comma_that_is_not_ignored_is_the_patterns_to_match() {
        let text = "x = (a,)\ny = f(a,)\n";
        let arena = PYTHON.parse(text).unwrap();
        assert!(!ignored_by_matcher(&arena, text.find("a,)").unwrap() + 1));
        assert!(ignored_by_matcher(&arena, text.rfind("a,)").unwrap() + 1));
        // Every other kind of bracket the lexer lists: its trailing comma is layout to the
        // matcher, and so to the edit.
        let text = "l = [a,]\ns = {a,}\nd = {a: b,}\nv = x[a, b,]\nt = (a, b,)\n\
                    from m import (a,)\nclass C(B,):\n    def f(self, a,):\n        pass\n\
                    with (open(p), open(q),):\n    pass\nmatch v:\n    case [a,]:\n        \
                    pass\ndef g[T,](): pass\n";
        let arena = PYTHON.parse(text).unwrap();
        let ending: Vec<_> = PYTHON
            .lex(text)
            .brackets
            .into_iter()
            .filter_map(|b| b.trailing_comma.map(|comma| (comma, b)))
            .collect();
        assert_eq!(ending.len(), 11, "{ending:?}");
        for (comma, bracket) in ending {
            assert!(
                ignored_by_matcher(&arena, comma),
                "{:?}",
                &text[bracket.open..=bracket.close]
            );
        }
        // A one-element tuple's comma is the pattern's own, so the rewrite says what becomes of
        // it.
        assert_eq!(ok("f(($a,))", "g([$a])", "f((x,))\n"), "g([x])\n");
    }

    #[test]
    fn a_trailing_comma_goes_with_a_bracket_the_rewrite_deletes() {
        // Unwrapping a call deletes its brackets, and the comma that asked for its contents one
        // to a line goes with them.
        assert_eq!(ok("wrap($x)", "$x", "y = wrap(\n    a,\n)\n"), "y = a\n");
        // So does one split into two, and one only a dropped hole held.
        assert_eq!(
            ok(
                "grid[$i, $j]",
                "grid[$i][$j]",
                "v = grid[\n    i,\n    j,\n]\n"
            ),
            "v = grid[i][j]\n"
        );
        assert_eq!(ok("[$a, $b]", "$b", "v = [x, d[k],]\n"), "v = d[k]\n");
        assert_eq!(
            ok("f($a, g($b))", "h(k($a, $b))", "f(x, g(\n    y,\n))\n"),
            "h(k(x, y))\n"
        );
    }

    #[test]
    fn a_bracket_an_unnamed_hole_matched_is_the_holes() {
        // Dropped with what `$_` or `$...` matched, as a named hole's would be.
        assert_eq!(ok("f($_, $x)", "g($x)", "f([a,], b)\n"), "g(b)\n");
        // Not the pattern's, so not carried to a bracket of the rewrite's own that holds no hole
        // either.
        assert_eq!(ok("f($_, $x)", "g($x, [0])", "f([a,], b)\n"), "g(b, [0])\n");
        assert_eq!(
            ok(
                "f($a, $...)",
                "g($a)",
                "f(\n    x,\n    dict(\n        k=1,\n    ),\n)\n"
            ),
            // The call's own comma is carried; the one inside `dict(...)` went with it.
            "g(\n    x,\n)\n"
        );
    }

    #[test]
    fn a_brackets_layout_goes_to_the_outermost_of_brackets_nested_round_the_same_holes() {
        assert_eq!(
            ok("f($x)", "g(h($x))", "f(\n    long_argument,\n)\n"),
            "g(\n    h(long_argument),\n)\n"
        );
        assert_eq!(
            ok("f($x, $y)", "g(h(k($x, $y)))", "f(a,\n  b,)\n"),
            "g(h(k(a,\n  b)),)\n"
        );
    }

    #[test]
    fn a_trailing_comma_that_could_go_to_more_than_one_bracket_is_refused() {
        // Two brackets in the rewrite hold no hole, where the match has one.
        let why = replaced("f([1], $a)", "g([1], [2], $a)", "f([1,], x)\n")
            .expect_err("more than one counterpart");
        assert!(
            why.starts_with("1:5: the trailing comma before \"]\" is in the match"),
            "{why}"
        );
        assert!(
            why.contains("has 2 brackets holding no hole where the match has 1"),
            "{why}"
        );
    }

    #[test]
    fn a_trailing_comma_that_would_change_the_rewrites_meaning_is_refused() {
        // Brackets round an expression: a comma would make them a tuple.
        let why = replaced(
            "max($a, $b)",
            "($a if $a > $b else $b)",
            "m = max(\n    x,\n    y,\n)\n",
        )
        .expect_err("a tuple made");
        assert!(why.contains("it would change what the code means"), "{why}");
        assert!(
            replaced(
                "isinstance($x, $t)",
                "(type($x) is $t)",
                "if isinstance(\n    value,\n    int,\n):\n    pass\n"
            )
            .is_err()
        );
    }

    #[test]
    fn a_capture_python_would_read_with_its_surroundings_is_refused() {
        // Each place an operator, a sign, an attribute, a call or a subscript would take in part
        // of what the hole captured, with the rewrite that works.
        for (pattern, with, text, capture, works) in [
            ("dbl($a)", "$a * 2", "r = dbl(a + b)\n", "a + b", "($a) * 2"),
            ("dbl($a)", "$a ** 2", "r = dbl(-a)\n", "-a", "($a) ** 2"),
            // Python reads a leading minus as binding less tightly than `**`.
            ("dbl($a)", "$a ** 2", "r = dbl(-1)\n", "-1", "($a) ** 2"),
            (
                "dbl($a)",
                "$a.double()",
                "r = dbl(a + b)\n",
                "a + b",
                "($a).double()",
            ),
            ("neg($a)", "-$a", "r = neg(a - b)\n", "a - b", "-($a)"),
            (
                "one($f)",
                "$f()",
                "r = one(lambda: 0)\n",
                "lambda: 0",
                "($f)()",
            ),
            ("dbl($a)", "$a[0]", "r = dbl(a or b)\n", "a or b", "($a)[0]"),
        ] {
            let why = replaced(pattern, with, text).expect_err(with);
            assert!(
                why.starts_with(&format!(
                    "1:5: what ${} captured, {capture:?}, would not be code of its own",
                    &with[with.find('$').unwrap() + 1..][..1]
                )),
                "{why}"
            );
            assert!(why.ends_with(&format!("as in {works:?}")), "{why}");
            // And as the message says, it is written with the brackets, meaning what it says.
            let works = ok(pattern, works, text);
            assert!(works.contains(&format!("({capture})")), "{works}");
        }
        // A bare tuple written where one argument goes would be two.
        let why = replaced(
            "return $x",
            "return wrap($x)",
            "def f():\n    return a, b\n",
        )
        .expect_err("two arguments");
        assert!(why.starts_with("2:5: what $x captured, \"a, b\""), "{why}");
        assert!(why.ends_with("as in \"return wrap(($x))\""), "{why}");
        assert_eq!(
            ok(
                "return $x",
                "return wrap(($x))",
                "def f():\n    return a, b\n"
            ),
            "def f():\n    return wrap((a, b))\n"
        );
        // A sequence is a run of code, so it may stand as several, but only as siblings: here the
        // first would become part of `1 + a`.
        assert_eq!(ok("f($xs...)", "g($xs...)", "f(a, b)\n"), "g(a, b)\n");
        let why = replaced("f($xs...)", "f(1 + $xs...)", "f(a, b)\n").expect_err("regrouped");
        assert!(
            why.ends_with(
                "write the hole where its items stand apart from what is around it, as among a \
                 call's arguments, since brackets round it would make them one tuple"
            ),
            "{why}"
        );
        // Only the line of a longer template that holds the hole is shown, without its indent.
        let why = replaced("f($a)", "g(\n    $a * 2,\n)", "y = f(x + 1)\n").expect_err("regrouped");
        assert!(why.ends_with("as in \"($a) * 2,\""), "{why}");
        // Brackets that only wrap a capture are its own, but not those of the code inside them.
        let text = "mock_kalls = ([call(), call('foo')])\n";
        assert_eq!(ok("$x = $y", "$x = $y", text), text);
        assert_eq!(
            ok("f($a)", "$a * 2", "y = f(([a, b]))\n"),
            "y = ([a, b]) * 2\n"
        );
        // Nothing is said of a capture that is one piece of code wherever it goes - a name, a
        // call, a literal, or one in brackets of its own - and its text is written as it was.
        for (text, out) in [
            ("y = f(x)\n", "y = x * 2\n"),
            ("y = f(g(x))\n", "y = g(x) * 2\n"),
            ("y = f(1)\n", "y = 1 * 2\n"),
            ("y = f((x + 1))\n", "y = (x + 1) * 2\n"),
        ] {
            let done = written("f($a)", "$a * 2", text);
            assert_eq!((done.text.as_str(), done.questioned.len()), (out, 0));
        }
    }

    #[test]
    fn a_rewrites_line_breaks_are_the_files_own() {
        assert_eq!(
            ok("f($a)", "if $a:\n    g()", "if x:\r\n    f(a)\r\n"),
            "if x:\r\n    if a:\r\n        g()\r\n"
        );
        // A break inside one of the template's strings is part of its value.
        assert_eq!(
            ok("f($a)", "g('''x\ny''', $a)", "f(a)\r\n"),
            "g('''x\ny''', a)\r\n"
        );
    }

    #[test]
    fn a_match_inside_anothers_hole_is_rewritten_first() {
        // Two matches starting together, the outer holding the inner in its callee.
        assert_eq!(ok("$f($x)", "$f($x)", "a(b)(c)\n"), "a(b)(c)\n");
        assert_eq!(
            ok("$f($x)", "call($f, $x)", "a(b)(c)\n"),
            "call(call(a, b), c)\n"
        );
        // An outer call with two arguments is no match of `f($x)`; the calls in it are.
        assert_eq!(ok("f($x)", "g($x)", "f(f(1))\n"), "g(g(1))\n");
        assert_eq!(
            ok("f($x)", "g($x)", "y = f(f(f(1)), f(2))\n"),
            "y = f(g(g(1)), g(2))\n"
        );
        // A block unwrapped round one already unwrapped moves out again.
        assert_eq!(
            ok(
                "with $m:\n    $body...",
                "$body...",
                "def f():\n    with a:\n        with b:\n            x()\n        y()\n"
            ),
            "def f():\n    x()\n    y()\n"
        );
        // What the inner rewrite refuses is named where it was.
        let why = replaced("f($a)", "$a * 2", "y = f(f(x + 1))\n").expect_err("regrouped");
        assert!(why.starts_with("1:7: what $a captured, \"x + 1\""), "{why}");
    }

    #[test]
    fn a_sequence_around_a_keyword_found_by_its_name_writes_what_it_took_without_it() {
        let pattern = "run($a..., timeout=$t)";
        let with = "run($a..., timeout=10)";
        assert_eq!(
            ok(pattern, with, "run(cmd, timeout=5, check=True)\n"),
            "run(cmd, check=True, timeout=10)\n"
        );
        assert_eq!(
            ok(pattern, with, "run(cmd, check=True, timeout=5)\n"),
            "run(cmd, check=True, timeout=10)\n"
        );
        assert_eq!(
            ok(
                "run($a..., b=$x, d=$y)",
                "run($a..., d=$x)",
                "run(a=1, b=2, c=3, d=4, e=5)\n"
            ),
            "run(a=1, c=3, e=5, d=2)\n"
        );
        // A comment after the found item stays with what the sequence took.
        assert_eq!(
            ok(
                pattern,
                with,
                "run(cmd, timeout=5,  # why\n    check=True)\n"
            ),
            "run(cmd,  # why\n    check=True, timeout=10)\n"
        );
        // One between the item before and the found item is in no capture, as any is.
        let refused = replaced(
            pattern,
            with,
            "run(cmd,  # note\n    timeout=5, check=True)\n",
        )
        .expect_err("a comment in what was left out is dropped");
        assert!(refused.contains("the comment \"# note\""), "{refused}");
    }

    #[test]
    fn a_mistyped_template_keeps_the_error_its_text_earns() {
        let pattern = PYTHON
            .compile_pattern("g($a)")
            .expect("the pattern compiles");
        for (template, message) in [
            ("f(x $a)", "Expected `,`, found identifier"),
            (
                "f(k=1, $a.y)",
                "Positional argument cannot follow keyword argument",
            ),
        ] {
            let err = PYTHON
                .compile_rewrite(template, &pattern)
                .expect_err("the template is not Python")
                .to_string();
            assert!(err.ends_with(message), "{template}: {err}");
        }
    }

    #[test]
    fn a_template_may_put_a_hole_after_a_keyword_or_among_a_dicts_entries() {
        assert_eq!(
            ok(
                "run($a..., check=$c)",
                "run(check=$c, $a...)",
                "run(timeout=5, check=True)\n"
            ),
            "run(check=True, timeout=5)\n"
        );
        // One capture is one piece of code wherever it is written: in a string too.
        assert_eq!(
            ok(
                "run($a..., timeout=$t)",
                "log(\"$a\")",
                "run(cmd, timeout=5, check=True)\n"
            ),
            "log(\"cmd, check=True\")\n"
        );
        // What is not Python is the run's to refuse, by parsing what the edit leaves, as the
        // language guide's example shows.
        assert_eq!(
            ok(
                "run($a..., check=$c)",
                "run(check=$c, $a...)",
                "run(cmd, check=True)\n"
            ),
            "run(check=True, cmd)\n"
        );
        assert_eq!(
            ok(
                "{\"k\": $v, $r...}",
                "{$r..., \"k\": $v}",
                "d = {\"k\": 1, \"j\": 2}\n"
            ),
            "d = {\"j\": 2, \"k\": 1}\n"
        );
    }

    #[test]
    fn matches_that_overlap_outside_each_others_holes_are_refused() {
        // Runs of statements tried from every start overlap without one being inside the other.
        let why = replaced("a()\na()", "b()", "a()\na()\na()\n").expect_err("overlapping runs");
        assert!(
            why.starts_with("2:1: this match overlaps the one at line 1, column 1"),
            "{why}"
        );
    }

    #[test]
    fn a_comment_at_a_brackets_edge_goes_with_the_bracket() {
        // Before the first item, and after the last; layout with no comment is the template's.
        assert_eq!(
            ok("f($a)", "g($a)", "f(  # first\n    x\n)\n"),
            "g(  # first\n    x\n)\n"
        );
        assert_eq!(
            ok("f($a)", "g($a)", "f(\n    x  # last\n)\n"),
            "g(\n    x  # last\n)\n"
        );
        assert_eq!(
            ok("f($a)", "g($a)", "f(\n    x,  # last\n)\n"),
            "g(\n    x,  # last\n)\n"
        );
        // So rewriting a call to itself changes nothing.
        let text = "self.assertEqual(  # inputs are iterators\n    fmean(a),\n    fmean(b))\n";
        assert_eq!(
            ok(
                "self.assertEqual($args...)",
                "self.assertEqual($args...)",
                text
            ),
            text
        );
        // A bracket the rewrite deletes cannot take a comment with it.
        let why = replaced("wrap($x)", "$x", "y = wrap(  # note\n    a\n)\n")
            .expect_err("a comment with nowhere to go");
        assert!(
            why.starts_with("1:12: the comment \"# note\" is in the match"),
            "{why}"
        );
        assert!(why.contains("is not in the rewrite"), "{why}");
        // Nor meet one the template wrote at the same edge.
        let why = replaced("f($a)", "g(  # mine\n    $a)", "f(  # theirs\n    x\n)\n")
            .expect_err("two comments at one edge");
        assert!(why.contains("which stands first cannot be told"), "{why}");
    }

    #[test]
    fn a_value_continued_from_the_line_before_keeps_its_lines() {
        // A continuation after `=` stays where the rewrite adds a bracket round the value, and
        // the value's later lines with it, as they were.
        let text = "expected = \\\n    [('a', 'b')] + \\\n    more\n";
        assert_eq!(
            ok("$x = $y", "$x = ($y)", text),
            "expected = \\\n    ([('a', 'b')] + \\\n    more)\n"
        );
        let text = "x = \\\n    [1,\n     2]\n";
        assert_eq!(
            ok("$x = $y", "$x = ($y)", text),
            "x = \\\n    ([1,\n     2])\n"
        );
        // Where it does not, the continuation is the file's, and stays.
        assert_eq!(ok("$x = $y", "$x = $y", text), text);
    }

    #[test]
    fn layout_at_a_brackets_edge_is_the_files_where_the_template_writes_none() {
        let text = "self.assertEqual(\n    a,\n    b\n)\n";
        assert_eq!(
            ok(
                "self.assertEqual($args...)",
                "self.assertEqual($args...)",
                text
            ),
            text
        );
        assert_eq!(
            ok("self.assertEqual($args...)", "check($args...)", text),
            "check(\n    a,\n    b\n)\n"
        );
        // Where the template writes layout of its own there, it stands.
        assert_eq!(ok("f($a)", "g( $a )", "f(\n    x\n)\n"), "g( x )\n");
    }

    #[test]
    fn layout_between_two_holes_is_the_files_where_the_code_between_matches_token_for_token() {
        // Inside a bracket a line break means nothing, so the file's stands, with its comment.
        assert_eq!(
            ok(
                "isinstance($x, $t)",
                "is_a($x, $t)",
                "isinstance(x,\n           T)\n"
            ),
            "is_a(x,\n           T)\n"
        );
        assert_eq!(
            ok("f($x, $y)", "g($x, $y)", "f(a,  # why\n  b)\n"),
            "g(a,  # why\n  b)\n"
        );
        // Reordered, the layout between the places stays, whichever hole fills each; but a
        // comment there, written about the code beside it, is not moved to other code.
        assert_eq!(ok("f($x, $y)", "g($y, $x)", "f(a,\n  b)\n"), "g(b,\n  a)\n");
        assert!(replaced("f($x, $y)", "g($y, $x)", "f(a,  # about a\n  b)\n").is_err());
        // Where the code between differs but holds as many tokens, the template's tokens are
        // written into the file's layout, with the template's spacing within a line beside
        // them.
        assert_eq!(
            ok("f($x, $y)", "g($x + $y)", "f(a,\n  b)\n"),
            "g(a +\n  b)\n"
        );
        // Where it holds more or fewer, the tokens both share keep the layout between them, and
        // a line break at either end of what differs stays.
        assert_eq!(
            ok("f($x, $y)", "g($x not in $y)", "f(a,\n  b)\n"),
            "g(a not in\n  b)\n"
        );
        assert_eq!(
            ok("$a in $b", "$a not in $b", "x = (a\n     in b)\n"),
            "x = (a\n     not in b)\n"
        );
        assert_eq!(
            ok("$a + 1", "$a + 1 + 2", "x = (aaa\n     + 1)\n"),
            "x = (aaa\n     + 1 + 2)\n"
        );
        // A word swapped in beside a name is spaced from it, never run into it.
        assert_eq!(ok("$a - $b", "$a and $b", "x = a-b\n"), "x = a and b\n");
        // Whitespace inside a string between them is code, not layout: the template's stands.
        assert_eq!(
            ok(
                "fmt($a, \"%s:%s\", $b)",
                "fmt($a, \"%s: %s\", $b)",
                "fmt(x, \"%s:%s\", y)\n"
            ),
            "fmt(x, \"%s: %s\", y)\n"
        );
    }

    #[test]
    fn layout_between_a_hole_and_an_item_beside_it_is_the_files() {
        let text = "f(\n    1,\n    2,\n    3,\n)\n";
        assert_eq!(
            ok("f($a..., 3)", "f($a..., 4)", text),
            "f(\n    1,\n    2,\n    4,\n)\n"
        );
        assert_eq!(
            ok("f(1, $a...)", "f(0, $a...)", text),
            "f(\n    0,\n    2,\n    3,\n)\n"
        );
        // With a comment there, the file's stands with it.
        assert_eq!(
            ok("f($a, 3)", "g($a, 4)", "f(x,  # why\n  3)\n"),
            "g(x,  # why\n  4)\n"
        );
        // Where the template writes a comment there, its layout stands.
        assert_eq!(
            ok("f($a, 3)", "g($a,  # now\n  4)", "f(x,\n  3)\n"),
            "g(x,  # now\n  4)\n"
        );
        // A comma after the match is outside it, and is never read as one beside a hole.
        assert_eq!(ok("$a + $b", "$a + $b", "f(n + 1, 2)\n"), "f(n + 1, 2)\n");
        assert_eq!(ok("$a + $b", "$a - $b", "f(n + 1, 2)\n"), "f(n - 1, 2)\n");
        // Where the file has no item beside the capture, the template's layout stands.
        assert_eq!(
            ok("f($a)", "f($a, 4)", "f(\n    x\n)\n"),
            "f(\n    x, 4\n)\n"
        );
    }

    #[test]
    fn a_bracket_a_pattern_cannot_write_is_kept_with_its_layout() {
        let text = "from m import (\n    a,\n    e,\n    b,\n)\n";
        assert_eq!(
            ok("from m import $n...", "from k import $n...", text),
            "from k import (\n    a,\n    e,\n    b,\n)\n"
        );
        assert_eq!(
            ok(
                "from m import $a..., e, $b...",
                "from m import $a..., g, $b...",
                text
            ),
            "from m import (\n    a,\n    g,\n    b,\n)\n"
        );
        // A tuple's brackets are the tuple's, and stay where the template writes the tuple.
        assert_eq!(
            ok("x = $a, $b", "y = $a, $b", "x = (\n    1,\n    2,\n)\n"),
            "y = (\n    1,\n    2,\n)\n"
        );
        // A subscript's brackets are its own: the template's stand, and none is added round it.
        assert_eq!(ok("a[$i]", "b[$i]", "a[i]\n"), "b[i]\n");
        assert_eq!(ok("$x[$i]", "$x[$i]", "a[i]\n"), "a[i]\n");
        assert_eq!(ok("f(a[$i])", "g(b[$i])", "f(a[i])\n"), "g(b[i])\n");
        // Without one in the file, none is added.
        assert_eq!(
            ok(
                "from m import $n...",
                "from k import $n...",
                "from m import a, b\n"
            ),
            "from k import a, b\n"
        );
    }

    #[test]
    fn a_line_continued_by_a_backslash_stays_continued() {
        // Between two holes outside a bracket, where the code between is the same.
        assert_eq!(
            ok("$x[$i]", "$x[$i]", "b = bbbbb \\\n    [ccc]\n"),
            "b = bbbbb \\\n    [ccc]\n"
        );
        assert_eq!(
            ok("$a + $b", "$a + $b", "x = aaa \\\n    + bbb\n"),
            "x = aaa \\\n    + bbb\n"
        );
        assert_eq!(
            ok("$f.$g($a)", "$f.$g($a)", "x = obj \\\n    .meth(1)\n"),
            "x = obj \\\n    .meth(1)\n"
        );
        // A gap that ends with the continuation, after the operator.
        assert_eq!(
            ok("$a + $b", "$a + $b", "x = aaa + \\\nbbb\n"),
            "x = aaa + \\\nbbb\n"
        );
        assert_eq!(
            ok("$a + $b", "$a + $b", "x = aaa \\\r\n    + bbb\r\n"),
            "x = aaa \\\r\n    + bbb\r\n"
        );
        // At a bracket's edge, where it is layout.
        assert_eq!(
            ok("$x[$i]", "$x[$i]", "b = bbbbb[\n    ccc \\\n]\n"),
            "b = bbbbb[\n    ccc \\\n]\n"
        );
        // Inside a bracket round the whole match, a line break between holes stands too; where
        // the rewrite takes that bracket away, it would end the statement, so the template's
        // layout stands.
        assert_eq!(
            ok("$a + $b", "$a + $b", "x = (\n    a + b +\n    c\n)\n"),
            "x = (\n    a + b +\n    c\n)\n"
        );
        assert_eq!(
            ok("f($a + $b)", "$a + $b", "x = f(a +\n      b)\n"),
            "x = a + b\n"
        );
        // A bracket's edges in such a gap are the bracket's, carried with it, not the gap's: a
        // comment just inside it is carried once, not refused as written twice.
        let text = "x = [f(  # c\n    a)]\n";
        assert_eq!(ok("$f($args...)", "$f($args...)", text), text);
        // A comment ending in a backslash continues nothing, so the code after it is still
        // code: the comment is in no capture, and the edit is refused as without the backslash.
        // Taking the `-` out keeps the comment, backslash and all, where it stood.
        assert_eq!(
            ok("$a + -$b", "$a + $b", "x = (a +  # note \\\n     -b)\n"),
            "x = (a +  # note \\\n     b)\n"
        );
        // With other code between, token for token, the continuation stays; between a hole and
        // the match's end too.
        assert_eq!(
            ok("$a + $b", "$a - $b", "x = aaa \\\n    + bbb\n"),
            "x = aaa \\\n    - bbb\n"
        );
        assert_eq!(
            ok("$a + 1", "$a - 1", "x = aaa \\\n    + 1\n"),
            "x = aaa \\\n    - 1\n"
        );
        // Between a hole and the match's end, where code stands before the closing bracket,
        // only the layout just before the bracket is its edge: a split after the comma stays.
        let text = "x = g('n',\n      None)\n";
        assert_eq!(ok("$f($args..., None)", "$f($args..., None)", text), text);
        // And between the match's start and a hole.
        assert_eq!(
            ok("1 + $a", "2 - $a", "x = 1 \\\n    + aaa\n"),
            "x = 2 \\\n    - aaa\n"
        );
        // Where the brackets change, a line break stays where it is safe where it is written.
        assert_eq!(
            ok("$x[$i]", "$x.get($i)", "y = d \\\n    [k]\n"),
            "y = d \\\n    .get(k)\n"
        );
        assert_eq!(
            ok("$x[$i]", "$x.get($i, None)", "y = d[\n    k\n]\n"),
            "y = d.get(\n    k, None\n)\n"
        );
        // A line break deleted code leaves with no code after it does not dangle.
        assert_eq!(
            ok("$a + $a", "2 * $a", "x = (a\n     + a)\n"),
            "x = (2 * a)\n"
        );
        // Reordered, the layout between the places stays, whichever hole fills each.
        assert_eq!(
            ok("$a + $b", "$b + $a", "x = aaa \\\n    + bbb\n"),
            "x = bbb \\\n    + aaa\n"
        );
    }

    #[test]
    fn blank_lines_between_two_statement_holes_are_the_files() {
        let text = "class C:\n    def f(self):\n        pass\n\n    def g(self):\n        pass\n";
        assert_eq!(
            ok("class C:\n    $a\n    $b", "class D:\n    $a\n    $b", text),
            "class D:\n    def f(self):\n        pass\n\n    def g(self):\n        pass\n"
        );
        // Moved to another depth, the blank lines stand and the template's indentation is used.
        assert_eq!(
            ok(
                "def f():\n    $a\n    $b",
                "def f():\n    if c:\n        $a\n        $b",
                "def f():\n    x = 1\n\n\n    y = 2\n"
            ),
            "def f():\n    if c:\n        x = 1\n\n\n        y = 2\n"
        );
        // Where the template writes a blank line there, its layout stands.
        assert_eq!(
            ok(
                "class C:\n    $a\n    $b",
                "class D:\n    $a\n\n    $b",
                "class C:\n    x = 1\n\n    y = 2\n"
            ),
            "class D:\n    x = 1\n\n    y = 2\n"
        );
        // Where code stands between them in the template, its layout stands.
        assert_eq!(
            ok(
                "class C:\n    $a\n    $b",
                "class D:\n    $a\n    z = 0\n    $b",
                text
            ),
            "class D:\n    def f(self):\n        pass\n    z = 0\n    def g(self):\n        pass\n"
        );
    }

    #[test]
    fn a_comment_no_capture_writes_back_is_refused() {
        let why = replaced("f($x, $y)", "g($y, $x)", "f(a,  # why\n  b)\n")
            .expect_err("a dropped comment");
        assert!(why.starts_with("1:7: the comment \"# why\""), "{why}");
        // In a capture that is not written back, it would be dropped too.
        assert!(replaced("f($x, $y)", "g($x)", "f(a, [b,  # why\n  c])\n").is_err());
    }

    #[test]
    fn an_ascii_value_interpolates_into_bytes() {
        assert_eq!(ok("f($v)", "b\"key-$v\"", "f(ab)\n"), "b\"key-ab\"\n");
    }

    #[test]
    fn a_value_written_into_a_string_is_escaped_to_stay_text_and_questioned() {
        let done = written("f($v)", "\"pre $v\"", "f(\"\" + y + \"\")\n");
        assert_eq!(done.text, "\"pre \\\"\\\" + y + \\\"\\\"\"\n");
        let [questioned] = done.questioned.as_slice() else {
            panic!("{:?}", done.questioned);
        };
        assert!(
            questioned
                .why
                .starts_with("what $v captured, \"\\\"\\\" + y + \\\"\\\"\", holds"),
            "{}",
            questioned.why
        );
        // A line break in a one-line string, and braces in an f-string.
        assert_eq!(
            ok("f($v)", "\"pre $v\"", "f([1,\n   2])\n"),
            "\"pre [1,\\n   2]\"\n"
        );
        assert_eq!(
            ok("f($v)", "f\"value: $v\"", "f({y})\n"),
            "f\"value: {{y}}\"\n"
        );
        // Text that needs nothing escaped is written as it is, and questioned for nothing.
        let done = written("f($v)", "\"pre $v\"", "f('abc')\n");
        assert_eq!(
            (done.text.as_str(), done.questioned.len()),
            ("\"pre 'abc'\"\n", 0)
        );
    }

    #[test]
    fn a_value_a_string_cannot_hold_as_text_is_refused() {
        // A raw string cannot escape its own quote.
        let why = replaced("f($v)", "r\"pre $v\"", "f(\"a\")\n").expect_err("a raw string");
        assert!(
            why.starts_with(
                "1:1: what $v captured, \"\\\"a\\\"\", cannot be written into the string"
            ),
            "{why}"
        );
        // Nor can bytes hold other than ASCII.
        let why = replaced("f($v)", "b\"key-$v\"", "f(caf\u{e9})\n").expect_err("bytes");
        assert!(why.contains("cannot be written into the string"), "{why}");
        // A line break would end a comment.
        let why = replaced("f($v)", "g()  # was $v", "f([1,\n   2])\n").expect_err("a comment");
        assert!(why.contains("into a comment would end it"), "{why}");
    }

    #[test]
    fn code_that_no_longer_parses_between_levels_is_refused_where_it_was() {
        // The inner match's rewrite, `lambda 2: 0`, is not code the outer one can stand round.
        let why = replaced("f($x)", "lambda $x: 0", "y = f(f(2))\n").expect_err("between levels");
        assert!(
            why.starts_with("1:7: once the matches inside another match here are rewritten"),
            "{why}"
        );
    }

    /// A function indenting by two spaces, ahead of each case's own code, so the file has an
    /// indent unit to give a block on its header's line.
    const UNIT: &str = "def u():\n  pass\n";

    #[test]
    fn a_block_on_its_headers_line_gets_lines_of_its_own_for_several_statements() {
        // Under each header, both statements the rewrite writes, and the one after the match,
        // stay in the block; the line after it stays outside.
        for header in [
            "if x",
            "while x",
            "for i in r",
            "with x",
            "class C",
            "def f()",
        ] {
            let text = format!("{UNIT}{header}: a(); z()\ntail()\n");
            assert_eq!(
                ok("a()", "b()\nc()", &text),
                format!("{UNIT}{header}:\n  b()\n  c(); z()\ntail()\n"),
                "under {header:?}"
            );
        }
        let text = format!("{UNIT}if x:\n  pass\nelse: a(); z()\ntail()\n");
        assert_eq!(
            ok("a()", "b()\nc()", &text),
            format!("{UNIT}if x:\n  pass\nelse:\n  b()\n  c(); z()\ntail()\n")
        );
    }

    #[test]
    fn a_compound_statement_in_a_block_on_its_headers_line_gets_lines_and_ends_its_own() {
        // The template indents by four, the file by two: its block takes the file's unit.
        for header in [
            "if x",
            "while x",
            "for i in r",
            "with x",
            "class C",
            "def f()",
        ] {
            let text = format!("{UNIT}{header}: y(); a(); z()\ntail()\n");
            assert_eq!(
                ok("a()", "if c:\n    b()", &text),
                format!("{UNIT}{header}:\n  y()\n  if c:\n    b()\n  z()\ntail()\n"),
                "under {header:?}"
            );
        }
        let text = format!("{UNIT}if x:\n  pass\nelse: a(); z()\n");
        assert_eq!(
            ok("a()", "if c:\n    b()", &text),
            format!("{UNIT}if x:\n  pass\nelse:\n  if c:\n    b()\n  z()\n")
        );
    }

    #[test]
    fn indentation_is_read_where_the_match_stands_not_from_the_files_first_block() {
        let block = "def $f($~p...):\n    $body...";
        // A block indented by spaces in a file whose first block is indented by tabs.
        let mixed = "def t():\n\tif x:\n\t\treturn 1\n\n\ndef s():\n    if x:\n        return 2\n";
        assert_eq!(ok(block, block.replace("$~", "$").as_str(), mixed), mixed);
        // A block indented by three spaces.
        let odd = "class C:\n   def f(self):\n        return 1\n";
        assert_eq!(
            ok(
                "class $c($~b...):\n    $body...",
                "class $c($b...):\n    $body...",
                odd
            ),
            odd
        );
        // A block the rewrite adds round a match that holds none follows the block it stands in.
        assert_eq!(
            ok("x = 1", "if c:\n    x = 1", "class C:\n   x = 1\n"),
            "class C:\n   if c:\n      x = 1\n"
        );
        // Round a match that holds a block of its own, it takes that block's step.
        assert_eq!(
            ok(
                "def $f($~p...):\n    $body...",
                "if c:\n    def $f($p...):\n        $body...",
                "class C:\n    def f(self):\n      return 1\n"
            ),
            "class C:\n    if c:\n      def f(self):\n        return 1\n"
        );
        // The same where statements sharing a line are given lines of their own, and where the
        // template's block on its header's line is laid out round what it writes, in a file whose
        // first block is indented by tabs.
        let tabs_first = "def t():\n\tpass\n\n\nclass C:\n   def f(self):\n";
        assert_eq!(
            ok(
                "a()",
                "if q:\n    a()",
                &format!("{tabs_first}      if y: a(); b()\n")
            ),
            format!("{tabs_first}      if y:\n         if q:\n            a()\n         b()\n")
        );
        let body = format!("{tabs_first}      x = 1\n      y = 2\n");
        assert_eq!(
            ok(
                "def $f(self):\n    $body...",
                "def $f(self): $body...",
                &body
            ),
            body
        );
    }

    #[test]
    fn a_header_continued_over_lines_indents_its_block_from_its_first() {
        let text = format!("{UNIT}if (x and\n        y): a()\n");
        assert_eq!(
            ok("a()", "b()\nc()", &text),
            format!("{UNIT}if (x and\n        y):\n  b()\n  c()\n")
        );
    }

    #[test]
    fn a_statement_after_the_match_stays_out_of_a_block_the_rewrite_ends_with() {
        // In an indented block too, not only one on its header's line.
        let text = "def f():\n    a(); z()\n";
        assert_eq!(
            ok("a()", "if c:\n    b()", text),
            "def f():\n    if c:\n        b()\n    z()\n"
        );
        assert_eq!(
            ok("a()", "if c: b()", text),
            "def f():\n    if c: b()\n    z()\n"
        );
        // A comment the rewrite ends with would swallow it.
        assert_eq!(
            ok("a()", "b()  # note", text),
            "def f():\n    b()  # note\n    z()\n"
        );
        // A rewrite that is one line of simple statements leaves the line as it is.
        assert_eq!(ok("a()", "b()", text), "def f():\n    b(); z()\n");
        assert_eq!(
            ok("a()", "b()\nc()", text),
            "def f():\n    b()\n    c(); z()\n"
        );
    }

    #[test]
    fn a_compound_statement_after_a_semicolon_starts_a_line_of_its_own() {
        let text = "def f():\n    y(); a()\n";
        assert_eq!(
            ok("a()", "if c:\n    b()", text),
            "def f():\n    y()\n    if c:\n        b()\n"
        );
    }

    #[test]
    fn matches_beside_each_other_share_the_layout() {
        let text = format!("{UNIT}if x: y(); a(); a(); z()\nelse: a()\n");
        assert_eq!(
            ok("a()", "b()\nc()", &text),
            format!("{UNIT}if x:\n  y(); b()\n  c(); b()\n  c(); z()\nelse:\n  b()\n  c()\n")
        );
        let text = "def f():\n    a(); a()\n";
        assert_eq!(
            ok("a()", "if c:\n    b()", text),
            "def f():\n    if c:\n        b()\n    if c:\n        b()\n"
        );
    }

    #[test]
    fn a_block_on_its_headers_line_is_refused_lines_where_nothing_indents_a_block() {
        let why = replaced("a()", "b()\nc()", "if x: a(); z()\ntail()\n").unwrap_err();
        assert!(
            why.starts_with("1:7: the match is in a block written on its header's line"),
            "{why}"
        );
        // The rewrite's own indentation is a unit to use.
        assert_eq!(
            ok("a()", "if c:\n    b()", "if x: a()\n"),
            "if x:\n    if c:\n        b()\n"
        );
        // One line of simple statements needs none.
        assert_eq!(ok("a()", "b(); c()", "if x: a()\n"), "if x: b(); c()\n");
    }

    #[test]
    fn the_rules_for_statements_are_the_languages_own() {
        // The same text, parsed alike, edited by Python's rules and by a language's with no
        // statement separator and no block on its header's line.
        let unlaid = |pattern: &str, with: &str, text: &str| {
            edited_in(UNLAID, pattern, with, text)
                .expect("the edit is made")
                .expect("the pattern matches")
                .text
        };
        let text = format!("{UNIT}if x: a(); z()\n");
        assert_eq!(
            ok("a()", "b()\nc()", &text),
            format!("{UNIT}if x:\n  b()\n  c(); z()\n")
        );
        assert_eq!(
            unlaid("a()", "b()\nc()", &text),
            format!("{UNIT}if x: b()\nc(); z()\n")
        );
        assert_eq!(deleted("a = 1", "a = 1; b = 2\n"), "b = 2\n");
        assert_eq!(unlaid("a = 1", "", "a = 1; b = 2\n"), "; b = 2\n");
    }

    #[test]
    fn statements_a_template_writes_after_a_colon_get_lines_of_their_own() {
        let text = "def f(p):\n  x = 1\n  return x\n";
        assert_eq!(
            ok("def f($p...): $b...", "def g($p...): $b...", text),
            "def g(p):\n  x = 1\n  return x\n"
        );
        // A compound statement after a semicolon there opens the whole block.
        let text = "def f():\n  if a:\n    b()\n";
        assert_eq!(
            ok("def f(): $b...", "def f(): x = 1; $b...", text),
            "def f():\n  x = 1\n  if a:\n    b()\n"
        );
        // In a block of the template's own, it starts a line of its own.
        assert_eq!(
            ok("def f(): $b...", "def f():\n    x = 1; $b...", text),
            "def f():\n  x = 1\n  if a:\n    b()\n"
        );
        // Captured from a one-line body, they fit on the template's line.
        assert_eq!(
            ok(
                "def f($p...): $b...",
                "def g($p...): $b...",
                "def f(p): x = 1; return x\n"
            ),
            "def g(p): x = 1; return x\n"
        );
    }

    #[test]
    fn an_edit_leaving_a_statement_outside_what_it_needs_is_refused() {
        for (text, what, needs) in [
            ("def f():\n    return 1\n", "return", "a function"),
            ("def f():\n    yield 1\n", "yield", "a function"),
            (
                "async def f():\n    await x\n",
                "await",
                "an async function",
            ),
        ] {
            let pattern = if what == "await" {
                "async def f(): $b..."
            } else {
                "def f(): $b..."
            };
            let why = replaced(pattern, "$b...", text).unwrap_err();
            assert_eq!(
                why,
                format!(
                    "1:1: the rewrite would leave `{what}` outside {needs}, which Python parses \
                     but refuses to run, so the file would no longer compile: keep `{what}` \
                     inside {needs} in the rewrite, or narrow the pattern so that it does not \
                     match here"
                )
            );
        }
        let text = "for i in r:\n    if x:\n        break\n    continue\n";
        let why = replaced("for $i in $r: $b...", "$b...", text).unwrap_err();
        assert!(
            why.starts_with("1:1: the rewrite would leave `break` outside a loop"),
            "{why}"
        );
        // Moved but still inside what it needs, it is accepted.
        assert_eq!(
            ok(
                "def f(): $b...",
                "def g():\n    $b...",
                "def f():\n    return 1\n"
            ),
            "def g():\n    return 1\n"
        );
    }

    #[test]
    fn a_statement_already_outside_what_it_needs_is_the_files_not_the_edits() {
        // A top-level await, as a notebook's exported script has, carried through a hole.
        assert_eq!(
            ok("print($x)", "log($x)", "print(await x)\n"),
            "log(await x)\n"
        );
    }

    #[test]
    fn a_statement_the_layout_cannot_keep_in_its_block_is_refused() {
        // After a backslash, the block on its header's line has no colon before it to lay out
        // from, so the rewrite's second line would leave the block.
        let text = format!("{UNIT}if x: \\\n    a(); z()\n");
        let why = replaced("a()", "b()\nc()", &text).unwrap_err();
        assert_eq!(why, format!("4:5: {LEFT_BLOCK}"));
    }

    #[test]
    fn a_block_with_no_space_after_its_headers_colon_is_laid_out() {
        assert_eq!(
            ok("a()", "b()\nc()", &format!("{UNIT}if x:a()\n")),
            format!("{UNIT}if x:\n  b()\n  c()\n")
        );
        assert_eq!(
            ok("a()", "if c:\n    b()", "if x:a(); z()\n"),
            "if x:\n    if c:\n        b()\n    z()\n"
        );
    }

    #[test]
    fn a_templates_own_block_that_nothing_indents_is_refused_with_its_own_reason() {
        let text = "x = 1\ny = 2\nv = 3\nw = 3\n";
        let why = replaced("x = 1\n$rest...\nw = 3", "if c: $rest...\nw = 3", text).unwrap_err();
        assert!(
            why.starts_with(
                "1:1: what $rest captured needs lines of its own where the rewrite writes it, \
                 in a block of the rewrite's written on its header's line"
            ),
            "{why}"
        );
    }

    #[test]
    fn async_with_and_for_left_outside_an_async_function_are_refused() {
        let text = "async def main():\n    async with lock:\n        count += 1\n";
        let why = replaced("async def main(): $b...", "$b...", text).unwrap_err();
        assert!(
            why.starts_with("1:1: the rewrite would leave `async with` outside an async function"),
            "{why}"
        );
        let text = "async def main():\n    async for a in b:\n        pass\n";
        let why = replaced("async def main(): $b...", "def main():\n    $b...", text).unwrap_err();
        assert!(
            why.starts_with("1:1: the rewrite would leave `async for` outside an async function"),
            "{why}"
        );
    }

    #[test]
    fn an_await_in_a_generator_expression_needs_no_async_function() {
        let text = "async def f():\n    return (await g(x) for x in y)\n";
        assert_eq!(
            ok("async def f(): $b...", "def f():\n    $b...", text),
            "def f():\n    return (await g(x) for x in y)\n"
        );
    }
}
