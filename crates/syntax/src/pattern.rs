// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Gavin Lucas

//! A structural pattern: a snippet of a language parsed into an arena, with holes.

use crate::{Arena, NodeId};

/// The length in bytes of the hole name `text` starts with, or 0 if it starts with none.  A
/// hole is quaff's, not the edited language's, so its name follows one rule whatever language a
/// pattern is in, the rule a script's `$name` follows everywhere else: ASCII letters, digits and
/// `_`, not starting with a digit.
#[must_use]
pub fn hole_name_len(text: &str) -> usize {
    let bytes = text.as_bytes();
    match bytes.first() {
        Some(c) if c.is_ascii_alphabetic() || *c == b'_' => {}
        _ => return 0,
    }
    bytes
        .iter()
        .position(|c| !c.is_ascii_alphanumeric() && *c != b'_')
        .unwrap_or(bytes.len())
}

/// One hole in a pattern: what it binds, and whether it stands for one node or a sequence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hole {
    /// The name it binds, or `None` for `$_` and `$...`, which bind nothing.
    pub name: Option<String>,
    /// Whether it stands for a sequence of one or more nodes, `$name...` and `$...`, rather
    /// than one node.
    pub sequence: bool,
    /// Whether it may also match nothing, written with `~` after the `$`: a sequence of zero or
    /// more nodes, or zero or one node.  Where it matches nothing it takes a separator beside it
    /// with it, and where it can match something it does ([`crate::find`]).
    pub may_be_empty: bool,
}

/// A pattern: its own arena, and the nodes in it that are holes.
///
/// A hole is a node of the arena.  The node stands where the hole was written; what it is -
/// a name, a statement - is whatever the language's parser made of the placeholder the hole
/// was replaced by, and the matcher does not look inside it.
#[derive(Debug, Clone)]
pub struct Pattern {
    arena: Arena<'static>,
    holes: Vec<(NodeId, Hole)>,
    /// The holes that may be empty that are items of a list, in order.
    items: Vec<NodeId>,
    /// The nodes that are left out where every hole in them is empty, in order.
    vanishing: Vec<NodeId>,
}

impl Pattern {
    /// A pattern from its arena and its holes, each a node of that arena.
    ///
    /// # Panics
    ///
    /// If a hole names a node the arena does not have, or the same node twice, which is a
    /// defect in the language's pattern compiler.
    #[must_use]
    pub fn new(arena: Arena<'static>, mut holes: Vec<(NodeId, Hole)>) -> Pattern {
        holes.sort_by_key(|(node, _)| *node);
        assert!(
            holes
                .iter()
                .all(|(node, _)| arena.nodes().any(|n| n == *node)),
            "a pattern compiler named a hole outside its arena"
        );
        assert!(
            holes.windows(2).all(|pair| pair[0].0 != pair[1].0),
            "a pattern compiler named one node as two holes"
        );
        Pattern {
            arena,
            holes,
            items: Vec::new(),
            vanishing: Vec::new(),
        }
    }

    /// The same pattern with each hole's name as `name` gives it, from the hole's index in
    /// pre-order and the hole: what it marks, and each hole's kind, unchanged.
    #[must_use]
    pub fn renamed(&self, mut name: impl FnMut(usize, &Hole) -> Option<String>) -> Pattern {
        let holes = self
            .holes
            .iter()
            .enumerate()
            .map(|(i, (node, hole))| {
                let name = name(i, hole);
                (
                    *node,
                    Hole {
                        name,
                        ..hole.clone()
                    },
                )
            })
            .collect();
        Pattern {
            arena: self.arena.clone(),
            holes,
            items: self.items.clone(),
            vanishing: self.vanishing.clone(),
        }
    }

    /// The pattern with `items` marked as items of a list ([`Pattern::is_item`]): each a hole
    /// that may be empty.
    ///
    /// # Panics
    ///
    /// If one is not such a hole, which is a defect in the language's pattern compiler.
    #[must_use]
    pub fn with_items(mut self, mut items: Vec<NodeId>) -> Pattern {
        items.sort_unstable();
        assert!(
            items
                .iter()
                .all(|node| self.hole(*node).is_some_and(|hole| hole.may_be_empty)),
            "a pattern compiler marked as an item what is no hole that may be empty"
        );
        self.items = items;
        self
    }

    /// The pattern with `vanishing` marked as left out where every hole in them is empty
    /// ([`Pattern::vanishes`]): each a node that is no hole and holds holes, all of which may be
    /// empty.
    ///
    /// # Panics
    ///
    /// If one is not such a node, which is a defect in the language's pattern compiler.
    #[must_use]
    pub fn with_vanishing(mut self, mut vanishing: Vec<NodeId>) -> Pattern {
        vanishing.sort_unstable();
        assert!(
            vanishing.iter().all(|&node| {
                let inside: Vec<&Hole> = self.holes_within(node).map(|(_, hole)| hole).collect();
                self.hole(node).is_none()
                    && !inside.is_empty()
                    && inside.iter().all(|hole| hole.may_be_empty)
            }),
            "a pattern compiler marked as vanishing what is no node of holes that may be empty"
        );
        self.vanishing = vanishing;
        self
    }

    /// Whether `node`, a hole that may be empty, is an item of a list, whose separator beside it
    /// goes with it where it matches nothing: `f(1, $~a...)` then matches `f(1)`.  Elsewhere such
    /// a hole leaves out only itself, `return $~v` matching `return`.  Which places are lists is
    /// the language's, so its compiler says.
    #[must_use]
    pub fn is_item(&self, node: NodeId) -> bool {
        self.items.binary_search(&node).is_ok()
    }

    /// Whether `node` is left out where every hole in it is empty, as the language leaves out
    /// such a node where it holds nothing: Python's `class C():` is `class C:`, so
    /// `class $c($~b...)` matches `class C:`.  The language's compiler says which.
    #[must_use]
    pub fn vanishes(&self, node: NodeId) -> bool {
        self.vanishing.binary_search(&node).is_ok()
    }

    /// Whether a match may leave `node` out: a hole that may be empty, or a node that vanishes.
    #[must_use]
    pub fn may_be_left_out(&self, node: NodeId) -> bool {
        self.hole(node).is_some_and(|hole| hole.may_be_empty) || self.vanishes(node)
    }

    /// Every hole within `node`, itself included, in pre-order.
    pub fn holes_within(&self, node: NodeId) -> impl Iterator<Item = (NodeId, &Hole)> {
        let outer = self.arena.range(node);
        self.holes.iter().filter_map(move |(hole, spelled)| {
            let range = self.arena.range(*hole);
            (*hole >= node && outer.start <= range.start && range.end <= outer.end)
                .then_some((*hole, spelled))
        })
    }

    /// The pattern's arena, over the text its language's parser was given.
    #[must_use]
    pub fn arena(&self) -> &Arena<'static> {
        &self.arena
    }

    /// The hole `node` is, if it is one.
    #[must_use]
    pub fn hole(&self, node: NodeId) -> Option<&Hole> {
        self.holes
            .binary_search_by_key(&node, |(n, _)| *n)
            .ok()
            .map(|at| &self.holes[at].1)
    }

    /// Whether `node` is an item the code's items are searched for by its key, wherever they
    /// stand: one its arena marks keyed ([`Arena::key`]), whose key holds no hole.  Such an item
    /// is matched with one of the code's items of equal key among the same node's children, any
    /// of them where the code repeats the key, and the pattern's other items with what is left,
    /// in order, so that it divides nothing: two
    /// sequence holes with only such items between them stand together.  A key with a hole in
    /// it, as in `$k=$v`, could be any key, so that item keeps its place.
    #[must_use]
    pub fn found_by_key(&self, node: NodeId) -> bool {
        let Some(key) = self.arena.key(node) else {
            return false;
        };
        let range = self.arena.range(key);
        !self.holes.iter().any(|(hole, _)| {
            let inner = self.arena.range(*hole);
            range.start <= inner.start && inner.end <= range.end
        })
    }

    /// Whether `node` can bind the names inside it in more than one way: it holds a sequence
    /// hole, whose stop can move, or a node with an item found by its key, which can meet any of
    /// the items of a key the code repeats.  Otherwise each name in it binds one way.
    #[must_use]
    pub fn binds_more_than_one_way(&self, node: NodeId) -> bool {
        let outer = self.arena.range(node);
        // A descendant comes after its node in pre-order and lies within it; a hole that wraps
        // the node with the same range, as a statement holes its expression, lies within it but
        // before.
        let inside = |n: NodeId| {
            let range = self.arena.range(n);
            n >= node && outer.start <= range.start && range.end <= outer.end
        };
        self.holes
            .iter()
            .any(|(hole, spelled)| spelled.sequence && inside(*hole))
            || self
                .arena
                .nodes_within(outer.clone())
                .any(|n| inside(n) && n != node && self.found_by_key(n))
    }

    /// A hole in an item before an item found by its key ([`Pattern::found_by_key`]) among one
    /// node's children, naming a name the found item uses, where the found item holds a sequence
    /// hole or a found item of its own ([`Pattern::binds_more_than_one_way`]): the first such, if
    /// any.  An item found by its key is matched before the items that stand before it, so a
    /// name both use would be bound by the found item first, and it could bind the name in more
    /// than one way, which the items before it, matched
    /// after it, would have to choose among: the search orders the ways of binding a name by where
    /// the name is written, so it could miss a match.  Every language's compiler refuses such a
    /// pattern, and [`crate::find`] treats one as a defect in the compiler.
    #[must_use]
    pub fn shared_with_key(&self) -> Option<NodeId> {
        let within = |outer: NodeId| {
            let outer = self.arena.range(outer);
            move |entry: &&(NodeId, Hole)| {
                let range = self.arena.range(entry.0);
                outer.start <= range.start && range.end <= outer.end
            }
        };
        for node in self.arena.nodes() {
            let children: Vec<NodeId> = self.arena.children(node).collect();
            for (at, &found) in children.iter().enumerate() {
                if !self.found_by_key(found) {
                    continue;
                }
                if !self.binds_more_than_one_way(found) {
                    continue;
                }
                let inside: Vec<&(NodeId, Hole)> =
                    self.holes.iter().filter(within(found)).collect();
                let names: Vec<&str> = inside
                    .iter()
                    .filter_map(|(_, hole)| hole.name.as_deref())
                    .collect();
                for &before in &children[..at] {
                    if self.found_by_key(before) {
                        continue;
                    }
                    if let Some((hole, _)) =
                        self.holes.iter().filter(within(before)).find(|(_, hole)| {
                            hole.name
                                .as_deref()
                                .is_some_and(|name| names.contains(&name))
                        })
                    {
                        return Some(*hole);
                    }
                }
            }
        }
        None
    }

    /// Every hole, in the arena's pre-order.
    pub fn holes(&self) -> impl Iterator<Item = (NodeId, &Hole)> {
        self.holes.iter().map(|(node, hole)| (*node, hole))
    }

    /// A sequence hole, or a hole that may be empty, at the start or end of a pattern of several
    /// statements in a row, if the pattern has one, the leading one first: a hole nothing in the
    /// pattern bounds on that side.  Every language's compiler refuses such a pattern, and
    /// [`crate::find`] treats one as a defect in the compiler.
    ///
    /// A hole that may be empty there is bounded, taking one statement at most, but every match
    /// that takes one is found again from the next statement without it, so the same code would
    /// be matched twice over.
    ///
    /// A run of statements is matched wherever it can start, so such a hole would reach to the
    /// edge of the block it stands in - at a module's top level, most of a file - and a match
    /// that far beyond what the pattern spells is one an edit would destroy code with.  A
    /// sequence with fixed code on both sides, or inside a node such as a call or a function
    /// body, is bounded by that code and is not one of these.
    #[must_use]
    pub fn unbounded_sequence(&self) -> Option<NodeId> {
        let content: Vec<NodeId> = self.arena.children(self.arena.root()).collect();
        if content.len() < 2 {
            return None;
        }
        [content[0], content[content.len() - 1]]
            .into_iter()
            .find(|node| {
                self.hole(*node)
                    .is_some_and(|hole| hole.sequence || hole.may_be_empty)
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Builder, Kind, Language};

    fn call() -> Arena<'static> {
        let mut builder = Builder::new(Language::new("toy"), "f(x)").unwrap();
        builder.enter(Kind::new("Call"), 0..4);
        builder.enter(Kind::new("Name"), 0..1);
        builder.leave();
        builder.enter(Kind::new("Name"), 2..3);
        builder.leave();
        builder.leave();
        builder.finish().into_owned()
    }

    fn bound(name: &str) -> Hole {
        Hole {
            name: Some(name.to_owned()),
            sequence: false,
            may_be_empty: false,
        }
    }

    #[test]
    fn a_hole_is_found_by_its_node_and_the_rest_are_not_holes() {
        let arena = call();
        let nodes: Vec<_> = arena.nodes().collect();
        let pattern = Pattern::new(arena, vec![(nodes[2], bound("x"))]);
        assert_eq!(pattern.hole(nodes[2]), Some(&bound("x")));
        assert_eq!(pattern.hole(nodes[0]), None);
        assert_eq!(pattern.hole(nodes[1]), None);
        assert_eq!(pattern.holes().count(), 1);
        assert_eq!(pattern.arena().source(nodes[2]), "x");
    }

    #[test]
    fn holes_are_kept_in_pre_order_whatever_order_they_are_given_in() {
        let arena = call();
        let nodes: Vec<_> = arena.nodes().collect();
        let pattern = Pattern::new(arena, vec![(nodes[2], bound("b")), (nodes[1], bound("a"))]);
        let names: Vec<_> = pattern
            .holes()
            .map(|(_, h)| h.name.clone().unwrap())
            .collect();
        assert_eq!(names, ["a", "b"]);
    }

    /// Two statements, `a` then `b`, as children of a module, with the given nodes as sequence
    /// holes: 1 is `a`, 2 is `b`.
    fn run_of_two(sequences: &[usize]) -> Pattern {
        let mut builder = Builder::new(Language::new("toy"), "a\nb").unwrap();
        builder.enter(Kind::new("Module"), 0..3);
        builder.enter(Kind::new("Name"), 0..1);
        builder.leave();
        builder.enter(Kind::new("Name"), 2..3);
        builder.leave();
        builder.leave();
        let arena = builder.finish().into_owned();
        let nodes: Vec<_> = arena.nodes().collect();
        let holes = sequences
            .iter()
            .map(|&i| {
                (
                    nodes[i],
                    Hole {
                        name: None,
                        sequence: true,
                        may_be_empty: false,
                    },
                )
            })
            .collect();
        Pattern::new(arena, holes)
    }

    #[test]
    fn a_sequence_at_either_end_of_a_run_is_unbounded_and_the_leading_one_is_named_first() {
        let nodes: Vec<_> = run_of_two(&[]).arena().nodes().collect();
        assert_eq!(run_of_two(&[1]).unbounded_sequence(), Some(nodes[1]));
        assert_eq!(run_of_two(&[2]).unbounded_sequence(), Some(nodes[2]));
        assert_eq!(run_of_two(&[1, 2]).unbounded_sequence(), Some(nodes[1]));
        assert_eq!(run_of_two(&[]).unbounded_sequence(), None);
    }

    #[test]
    fn a_sequence_inside_one_node_is_bounded_by_it() {
        // `f(x)` as the one statement of a module, with `x` a sequence: the call bounds it.
        let mut builder = Builder::new(Language::new("toy"), "f(x)").unwrap();
        builder.enter(Kind::new("Module"), 0..4);
        builder.enter(Kind::new("Call"), 0..4);
        builder.enter(Kind::new("Name"), 0..1);
        builder.leave();
        builder.enter(Kind::new("Name"), 2..3);
        builder.leave();
        builder.leave();
        builder.leave();
        let arena = builder.finish().into_owned();
        let x = arena.nodes().nth(3).unwrap();
        let pattern = Pattern::new(
            arena,
            vec![(
                x,
                Hole {
                    name: None,
                    sequence: true,
                    may_be_empty: false,
                },
            )],
        );
        assert_eq!(pattern.unbounded_sequence(), None);
    }

    #[test]
    #[should_panic(expected = "a pattern compiler let through a sequence hole at the edge")]
    fn matching_a_pattern_with_an_unbounded_sequence_is_a_defect() {
        let pattern = run_of_two(&[1]);
        let target = run_of_two(&[]).arena().clone();
        let _ = crate::find(&pattern, &target);
    }

    #[test]
    #[should_panic(expected = "a pattern compiler named one node as two holes")]
    fn one_node_named_twice_is_a_defect() {
        let arena = call();
        let node = arena.nodes().nth(1).unwrap();
        let _ = Pattern::new(arena, vec![(node, bound("a")), (node, bound("b"))]);
    }

    #[test]
    #[should_panic(expected = "a pattern compiler named a hole outside its arena")]
    fn a_hole_outside_the_arena_is_a_defect() {
        let _ = Pattern::new(call(), vec![(NodeId(7), bound("a"))]);
    }
}
