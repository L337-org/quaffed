// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Gavin Lucas

//! Finding a structural pattern in one file's text.
//!
//! The file is parsed into an arena by its language's front end, the pattern's shape is looked
//! for in it (`quaffed-syntax`), and each match's byte range is turned into the line and column
//! an editor shows, counted as a textual search counts them.

use std::collections::BTreeMap;
use std::ops::Range;

use quaffed_syntax::{Arena, FrontEnd, NodeId, ParseError, Pattern, find, find_where};

use crate::search::{Match, Position};

/// One structural match: where it is, and the code it covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Its first and last character.
    pub at: Match,
    /// The code it covers, as a range of the text searched: a range rather than a copy, since
    /// matches can overlap, and copies of many long ones would hold far more than the text.
    pub range: Range<usize>,
}

/// Why a Python file could not be parsed: where its first error is, and what the parser said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unparsed {
    /// Where the error starts.
    pub at: Position,
    /// What the parser said, verbatim.
    pub message: String,
}

/// Whether a match in the file parsed into the arena given, binding a `where`'s names to the
/// nodes given, in order, passes.
pub type Holds<'a> = dyn Fn(&Arena<'_>, &[Option<NodeId>]) -> bool + 'a;

/// A `where` over what a pattern binds: the names it tests, and whether a match that binds them
/// to the nodes given, in that order, passes.
pub struct Where<'a> {
    /// The names, without `$`.
    pub names: Vec<&'a str>,
    /// Whether values bound to them pass.
    pub holds: Box<Holds<'a>>,
}

/// Every match of each of `patterns` in `text`, a file's decoded text in `language`, in source
/// order, kept by its `where` where it has one.
///
/// # Errors
///
/// Returns [`Unparsed`] if the text does not parse in its language, saying where and why; a file
/// that does not parse is searched for nothing.
pub fn search(
    language: &dyn FrontEnd,
    text: &str,
    patterns: &[(&Pattern, Option<&Where>)],
) -> Result<Vec<Vec<Found>>, Unparsed> {
    let arena = language.parse(text).map_err(|err| unparsed(text, err))?;
    let ranges: Vec<Vec<Range<usize>>> = patterns
        .iter()
        .map(|(pattern, filter)| {
            let found = match filter {
                None => find(pattern, &arena),
                Some(filter) => find_where(pattern, &arena, &filter.names, &mut |nodes| {
                    (filter.holds)(&arena, nodes)
                }),
            };
            found.into_iter().map(|m| m.range).collect()
        })
        .collect();
    // Every first and last character, placed in one walk of the text.
    let wanted: Vec<usize> = ranges
        .iter()
        .flatten()
        .flat_map(|range| [range.start, last_char(text, range)])
        .collect();
    let placed = positions(text, &wanted);
    Ok(ranges
        .into_iter()
        .map(|in_pattern| {
            in_pattern
                .into_iter()
                .map(|range| Found {
                    at: Match {
                        start: placed[&range.start],
                        end: placed[&last_char(text, &range)],
                    },
                    range,
                })
                .collect()
        })
        .collect())
}

/// Why `text` did not parse, placed in it: where the parser's error starts, or the start of the
/// file for text too long to parse at all.
pub(crate) fn unparsed(text: &str, err: ParseError) -> Unparsed {
    match err {
        ParseError::Invalid { message, offset } => Unparsed {
            at: positions(text, &[offset])[&offset],
            message,
        },
        ParseError::TooLong(err) => Unparsed {
            at: Position { line: 1, column: 1 },
            message: err.to_string(),
        },
    }
}

/// Where the last character of `range` starts; the start itself for an empty range.
pub(crate) fn last_char(text: &str, range: &Range<usize>) -> usize {
    text[range.clone()]
        .char_indices()
        .last()
        .map_or(range.start, |(i, _)| range.start + i)
}

/// The position of each of `offsets` in `text`, each the start of a character or the end of the
/// text, by one walk that counts lines and columns as a textual search does: LF, CRLF and a
/// lone CR each end a line, the LF of a CRLF on the CR's line, and a column is a character.
pub(crate) fn positions(text: &str, offsets: &[usize]) -> BTreeMap<usize, Position> {
    let mut wanted: Vec<usize> = offsets.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    let mut placed = BTreeMap::new();
    let mut next = wanted.iter().peekable();
    let mut line = 1;
    let mut column = 1;
    let mut previous = None;
    for (offset, c) in text.char_indices() {
        if previous == Some('\r') && c != '\n' {
            line += 1;
            column = 1;
        }
        while let Some(&o) = next.next_if(|&&o| o <= offset) {
            placed.insert(o, Position { line, column });
        }
        if next.peek().is_none() {
            return placed;
        }
        if c == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
        previous = Some(c);
    }
    // An offset at the end of the text, such as an error at the end of the file.
    if previous == Some('\r') {
        line += 1;
        column = 1;
    }
    for &offset in next {
        placed.insert(offset, Position { line, column });
    }
    placed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::languages::PYTHON;
    use proptest::prelude::*;
    use quaffed_encoding::Encoding;

    fn pos(line: usize, column: usize) -> Position {
        Position { line, column }
    }

    #[test]
    fn a_where_is_offered_the_nodes_a_match_binds_and_keeps_what_it_passes() {
        let pattern = PYTHON.compile_pattern("connect($a, $b)").unwrap();
        let text = "connect('https://x', port)\nconnect(r\"http://y\", 80)\n";
        let offered = std::cell::RefCell::new(Vec::new());
        let filter = Where {
            names: vec!["a", "b"],
            holds: Box::new(|arena: &Arena<'_>, nodes: &[Option<NodeId>]| {
                let nodes: Vec<NodeId> = nodes.iter().map(|node| node.expect("bound")).collect();
                offered.borrow_mut().push(
                    nodes
                        .iter()
                        .map(|&node| arena.source(node).to_owned())
                        .collect::<Vec<_>>(),
                );
                arena
                    .value(nodes[0])
                    .is_some_and(|v| v.starts_with("https"))
            }),
        };
        let found = search(PYTHON, text, &[(&pattern, Some(&filter))]).unwrap();
        assert_eq!(found[0].len(), 1);
        assert_eq!(
            &text[found[0][0].range.clone()],
            "connect('https://x', port)"
        );
        assert_eq!(
            *offered.borrow(),
            [vec!["'https://x'", "port"], vec!["r\"http://y\"", "80"]]
        );
    }

    #[test]
    fn a_match_is_placed_by_its_first_and_last_character() {
        let pattern = PYTHON.compile_pattern("connect($a)").unwrap();
        // On an attribute, `client.connect(host)` is another shape, so only the bare call matches.
        let text = "client.connect(x)\nif ready: connect(host)\n";
        let found = search(PYTHON, text, &[(&pattern, None)]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0],
            [Found {
                at: Match {
                    start: pos(2, 11),
                    end: pos(2, 23)
                },
                range: 28..41
            }]
        );
    }

    #[test]
    fn lines_and_columns_count_as_a_textual_search_counts_them() {
        // A lone CR and a CRLF each end a line, and a column is a character, not a byte.
        let text = "a = 1\rb = 'é'\r\nc = f(é)\n";
        let placed = positions(text, &[0, 6, 15, 16, 21]);
        assert_eq!(placed[&0], pos(1, 1));
        assert_eq!(placed[&6], pos(2, 1));
        // The LF of the CRLF is on the CR's line.
        assert_eq!(placed[&15], pos(2, 9));
        assert_eq!(placed[&16], pos(3, 1));
        assert_eq!(placed[&21], pos(3, 6));
        // The end of the text, after a final CR.
        assert_eq!(positions("a\r", &[2])[&2], pos(2, 1));
    }

    proptest! {
        /// The two tiers place a match alike: by its first and last character, over any mix of
        /// line endings and characters of any width.
        #[test]
        fn a_match_is_placed_as_a_textual_search_places_it(
            chars in prop::collection::vec(
                prop::sample::select(vec!['a', ' ', 'é', '€', '😀', '\r', '\n']),
                1..40,
            ),
            cuts in prop::collection::vec(any::<prop::sample::Index>(), 2..8),
        ) {
            let text: String = chars.iter().collect();
            let starts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
            let mut bounds: Vec<usize> = cuts.iter().map(|c| *c.get(&starts)).collect();
            bounds.push(text.len());
            bounds.sort_unstable();
            bounds.dedup();
            // Consecutive bounds are non-empty ranges in order, as a textual search finds them.
            let ranges: Vec<(usize, usize)> = bounds.windows(2).map(|w| (w[0], w[1])).collect();
            let textual = crate::search::positions(text.as_bytes(), Encoding::Utf8, &ranges);
            let wanted: Vec<usize> = ranges
                .iter()
                .flat_map(|&(start, end)| [start, last_char(&text, &(start..end))])
                .collect();
            let placed = positions(&text, &wanted);
            for (&(start, end), textual) in ranges.iter().zip(textual) {
                prop_assert_eq!(placed[&start], textual.start, "start of {:?}", start..end);
                let last = last_char(&text, &(start..end));
                prop_assert_eq!(placed[&last], textual.end, "end of {:?}", start..end);
            }
        }
    }

    #[test]
    fn a_match_that_spans_lines_ends_on_its_last_line() {
        let pattern = PYTHON.compile_pattern("f($a, $b)").unwrap();
        let text = "f(\n    1,\n    2,\n)\n";
        let found = search(PYTHON, text, &[(&pattern, None)]).unwrap();
        assert_eq!(
            found[0][0].at,
            Match {
                start: pos(1, 1),
                end: pos(4, 1)
            }
        );
    }

    #[test]
    fn a_file_that_does_not_parse_says_where_and_why() {
        let pattern = PYTHON.compile_pattern("f($a)").unwrap();
        let err = search(PYTHON, "x = 1\ndef (:\n", &[(&pattern, None)]).unwrap_err();
        assert_eq!(err.at, pos(2, 5));
        assert_eq!(err.message, "Expected an identifier");
    }

    #[test]
    fn text_too_long_to_parse_is_placed_at_the_start() {
        let err = ParseError::TooLong(quaffed_syntax::TooLong { len: 5_000_000_000 });
        let found = unparsed("x", err);
        assert_eq!(found.at, pos(1, 1));
        assert!(found.message.starts_with("the text is 5000000000 bytes"));
    }

    #[test]
    fn matches_inside_matches_are_each_placed() {
        let pattern = PYTHON.compile_pattern("f($x)").unwrap();
        let text = "f(f(1))\n";
        let found = search(PYTHON, text, &[(&pattern, None)]).unwrap();
        let texts: Vec<&str> = found[0].iter().map(|f| &text[f.range.clone()]).collect();
        assert_eq!(texts, ["f(f(1))", "f(1)"]);
        assert_eq!(
            found[0][1].at,
            Match {
                start: pos(1, 3),
                end: pos(1, 6)
            }
        );
    }
}
