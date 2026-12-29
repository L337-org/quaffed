# The syntax arena

`crates/syntax`, the `quaffed-syntax` crate: a parsed file as node kinds and byte ranges over
its text, **the same shape for every language**, and the front end, **the one interface through
which the engine reaches a language**.  Each language's adapter parses with its own parser and
builds an arena; the engine - matching, rewriting, the invariant checks - reads arenas and never a
parser's own types.

- This crate depends on no parser.  A second language's adapter depends on it, not on the Python
  adapter or its parser.
- `tests/no_dependencies.rs` fails on any dependency its `ALLOWED` does not name.  A dependency
  that is not a parser, such as quaff's own reading of a file's bytes, is added there
  deliberately.

## The shape

- **Nodes in pre-order**, in one vector; each node holds its kind, its byte range and the index
  just past its subtree, so a walk is a scan.
- **A kind is the parser's own name** (`StmtFunctionDef` for Python), so an adapter's kind list is
  held to its parser.  The exception is a node an adapter gives to what its parser holds as no
  node, such as Python's dict entry, `DictItem`, recorded as an exception where its adapter
  lists it.  An arena carries its language, and kinds are compared only within one.
- **A node's identity is its index**, a `NodeId`, meaningful only in that arena.  Nothing
  survives an edit and a re-parse.
- **Tokens beside the nodes**: a flat array sorted by position, each compared by its text or by a
  fixed text (`TokenText`).  Which tokens are kept is the adapter's choice, by the rule under
  *Matching*.
- **Dividers.**  A token that divides a list's items into runs without being an item, such as
  Python's `/` among parameters, is marked (`Builder::divider`), and a sequence takes it where it
  stands at its edge as well as between its items (`Matcher::can_stop`), so that a pattern need
  not spell it.  A sequence still takes at least one item.
- **Lists among children.**  An adapter marks each block's statements as a list, and nothing
  else, so a sequence hole or a run of statements stays inside one, and a node in a list is a
  statement: editing asks that (`Arena::list`), never a kind's name.  A statement holds a block
  where a statement stands inside it.
- **A value in place of children** (`Builder::value`): a string literal compares by its content,
  so its quotes and prefix take no part.
- **Items found by their key.**  An item whose place among its siblings means nothing, such as
  Python's keyword argument, is marked keyed (`Builder::keyed`); its first child is its key
  (`Arena::key`).

## What the ranges mean

**Byte ranges index the text the parser was given**: a decoded file's UTF-8 text, after any
byte-order mark, not its bytes on disk.  Turning text back into bytes is the encoding layer's job
(`encoding.md`), so no adapter maps offsets through a codec.

An adapter must keep three invariants:

1. every node's range lies inside the text;
2. a node's children are in source order and do not overlap;
3. each child lies inside its parent.

**The root's range is whatever the parser gives**, not necessarily the whole text; the text
before and after it is the arena's `leading` and `trailing`, and no node is invented to cover the
file.  So every byte is in exactly one place: the leading or trailing text, a childless node, or
between a node's edges and its children.  The round trip (`corpus.md`) prints an arena from those
places and requires the file's bytes back, which is what holds an adapter to the invariants.

## Offsets are 32-bit

Offsets are `u32`, as the parsers' own are.  `Builder::new` refuses longer text with `TooLong`
before the parser sees it, so a file too long is refused whole rather than partly searched or
edited.  A textual search never builds an arena, so is not limited.

## Patterns

A `Pattern` is a snippet compiled into an arena of its own with some nodes marked as holes
(`Hole`), so the matcher reads a pattern with the same walks as a file.  Compiling one is the
language's job, because how a hole survives a parser differs between languages (`python.md` for
Python).  A pattern owns its text (`Arena::into_owned`).  A node no text parses to on its own,
such as a decorator, is parsed inside the code it needs and lifted out (`Arena::lifted`).

## Matching

`find(pattern, arena)` gives every place a pattern's shape occurs.  `src/matching.rs` holds the
details; its module comment is the place to start, then `List`, `Matcher`, `Code` and
`Same::in_order`.

- **The matcher knows no language.**  What takes no part in a match is what the adapter leaves
  out of the tokens: comments, layout, and whatever else the language's meaning does not depend
  on, such as Python's parentheses that only wrap an expression.
- **Items found by their key** (`Pattern::found_by_key`) are built as a reordering of both sides'
  parts (`wanted_parts`, `views`, `taken_first`), so that nothing else in the matcher changes:
  every shortcut, memory and count of cost holds as for any list.  A code node seen this way is
  kept by an `Owner`, since two pattern nodes can see one code node differently.  A capture
  whose range spans found items says so in `Captured::left_out`, and a rewrite writes the range
  less those.
- **What may be left out** (`skips`): a hole that may be empty (`Hole::may_be_empty`), by itself,
  or where it is an item of a list (`Pattern::is_item`) with the separator before or after it,
  and a node that vanishes where every hole in it is empty (`Pattern::vanishes`).  Which holes
  are items and which nodes vanish is the language's, so its compiler marks them; the engine
  reads as the separator only the tokens between the item and its neighbour, or a divider
  beside it, and a divider is never part of one.  A sequence that may be empty may take a
  divider alone (`Matcher::may_end`).  `Matcher::step` and
  `Matcher::ways_step` try what is there first and leave a node out only after, so a `~` hole
  takes something where it can.  What may be left out is no fixed code: a run of fixed code
  ends before it, and a sequence before it is never settled by the code after it, in `List` and
  in `Cost::settled` alike.  An empty binding is equal only to another, judged without reading
  what the other holds (`Matcher::equal`), or a name used again would cost a comparison as long
  as its code at every stop.
- **The cost check does not count the ways of meeting a repeated key**, because code that repeats
  none has one way, and code that does is code a language such as Python refuses to run.  Its
  cost is the user's to see, in `docs/language.md`.
- **A run's own items compare in the order written**, not by key: a recorded exception in
  `principles.md` (principle 7), since runs are compared in constant time by hashes in source
  order.

### Limits on a pattern

The compiler enforces three limits, and `find` panics on a pattern that breaks any, as a defect
in its compiler:

- **A sequence hole may not start or end a run of statements** (`Pattern::unbounded_sequence`):
  nothing would bound it, so an edit would replace the rest of its block.  Nor may a hole that
  may be empty, which is bounded but would have every match that takes a statement found again
  without it.
- **Matching must stay at most quadratic in the code's length** (`Pattern::costly`, counted by
  `Cost`): a pattern is refused where a state of the search depends on more than two places the
  search can go more than one way.  Unbounded choices would make this pattern matching with
  variables, which is NP-complete.  The cost check's corpus and growth property hold it, by the
  checklist in `testing.md`.
  - Two sequences standing together in a run of statements are refused too (`Costly::Together`),
    since nothing settles how the statements divide between them.  A language's compiler refuses
    them in every other list as well, where it knows which places are lists; the engine does
    not.  Two sequences with only found items, or holes for one node that may be empty, between
    them stand together.
- **A found item holding a sequence shares no name with an item before it** in its list
  (`Pattern::shared_with_key`), or the search could miss a match.

### What the cost check counts

`Cost` follows the matcher's own shortcuts and memories (`List`, `Codes`, `Common`, `Joint`,
`Matcher::fixed`, `Matcher::node_ways`, `Matcher::ways`).  **How long each memory is kept is part
of what the cost check counts, so a change to either is a change to both.**

- The ways a rest can bind (`Matcher::ways`) are kept for every start among one node's parts,
  not per start: that makes a `where` over a run quadratic in time rather than cubic, at the
  cost of memory quadratic in the block's length in the worst case, paid only by the patterns
  whose search would otherwise take the cube.

### `where` and captures

- **A `where` over what a match binds** (`find_where`) keeps a match if any way of binding the
  names it tests satisfies it, never only the first way found; `Pattern::costly_with` counts the
  ways it gathers.
- **A name asked for only for its capture never steers the search** (`find_captured`,
  `find_where_captured`), so asking for captures never changes the matches.  It adds work only
  where a name is compared, bounded by `CaptureCheck::holds`, and the cost check needs no change
  for it.
- **Plain backtracking is kept as the reference**: the property tests
  `remembered_against_backtracking` and `trees` in `src/matching.rs` require both to find the
  same matches, and `trees` also holds both to an independent `Oracle`.  Named
  tests beside them hold each case where a shortcut must not apply, and the work's growth,
  counted rather than timed.

## Building one

An adapter walks its parser's tree once with a `Builder`.  **The builder does not check the range
invariants**, which would cost every parse; the round trip checks them over both corpora.  It
panics on misuse, such as a second root or a node left open, as a defect in the adapter.

## The front end

**A language is reached only through its `FrontEnd`** (`src/front.rs`), which its adapter
implements once, whatever tools it uses to answer: Python's uses Ruff, and quaff's own reading of
a Python file's bytes in `quaffed-encoding`.  Its questions, each documented on the trait:

- files: `claims` (by name alone, from `extensions`);
- reading: `declared_encoding`, `decode`, as the language's own reader would;
- compiling: `parse`, `compile_pattern`, `compile_rewrite`;
- what a rewrite needs beyond the arena: `lex`, `code_tokens`, `token_kinds`, `escaped`,
  `misplaced`;
- `kinds`, as its parser names them;
- **its rules for editing**, `editing`, one `Editing` value.

**The engine never spells a kind's name.**  A rule that holds for one parser's kinds would be
applied to another language's files, so what an edit needs to know of a node is asked of the
arena or of `editing`.  `no_source_spells_a_kind_of_any_language` in
`crates/quaffed/src/languages.rs` fails on a string literal in any other source file of the binary
that is a kind's name in any language in `LANGUAGES`, or the leading word two or more of its kinds
share.  `Editing` has public fields and no constructor, so a field added is a compile error in
every adapter until each states its answer: there is no honest default.

**Only quaff's own types cross it**, defined beside it or in `quaffed-encoding`: an arena, a
`Pattern`, a `Rewrite`, a `Lexed`, a decoded `Source`, a `Declared` encoding, and errors as a
`ParseError`, a `CompileError` or a `Refused` in the language's own words.  So the engine never
sees an adapter's type and never words a language's refusal for it.  Every question but `claims`
takes text rather than a file, so code embedded in another language's file can be asked about
once a scope can name it.

**A question added later has a default answer**, so every language already written compiles
unchanged.  A default is given only where an honest one exists, such as declaring no encoding,
and one that leaves something undone makes the engine refuse rather than guess (`escaped`).  A
language with only a parser implements the questions with no default and takes the rest.  A type
an adapter builds whose fields may grow is built through a constructor (`Rewrite::new`,
`CompileError::new`).  Any other change to what crosses is a compile error in the adapters, fixed
in the same change, since every crate is in one workspace.

**The binary names an adapter in one file**, `crates/quaffed/src/languages.rs`, whose `LANGUAGES`
lists each language's front end in the order the help gives them; `tests/adapter_containment.rs`
fails on any other file of the binary that names one.  A run finds each file's language there by
the file's name, and compiles every pattern for every language: `search.md` says what a pattern
means where files of several languages are in scope.

## Adding a language

1. Choose the parser for that language on its merits; there is no common parsing substrate.
2. Give it its own adapter crate, the only one allowed to name that parser's types, held with a
   containment test as `crates/quaffed/tests/ruff_containment.rs` does for Ruff.
3. List the parser's kinds in the adapter, held to the parser's own enumeration by the compiler
   where it has one, and give them as `FrontEnd::kinds`.
4. Build arenas with `Builder`, keeping the range invariants, and check them with a round trip
   over a corpus for that language.
5. Keep the tokens that carry meaning in that language, give a string literal its content as its
   value, and compile patterns, as `python.md` does for Python; hold the result with matching
   tests and properties like Python's.  Judge a token by whether the code means the same without
   it, not by whether the parser's tree records it: Python's compiler drops exactly the brackets
   that change nothing, but Clang keeps a node for C++'s, because `decltype((x))` is not
   `decltype(x)`.  Brackets that wrap an expression may still carry meaning, and then they take
   part.
6. Refuse a pattern `Pattern::unbounded_sequence`, `Pattern::costly` or
   `Pattern::shared_with_key` names, with an error that says where the hole is, since `find`
   panics on one.  Mark as keyed (`Builder::keyed`) each item whose place the language gives no
   meaning, with its key as its first child, and refuse two sequences with only found items
   between them as standing together.
7. Implement `FrontEnd` in the adapter, answering each question in the language's own terms.
   Take a default only where it is the truth for the language.  Where the language declares its
   encoding in its own text, answer `declared_encoding` and `decode` as its own reader does, with
   refusals in its own words and its declaration named as its users know it, and describe the
   rule in `encoding.md` beside Python's.
8. Add its front end to `LANGUAGES` in `crates/quaffed/src/languages.rs`, its adapter to the
   binary's `Cargo.toml`, and the adapter's crate name to `ADAPTERS` in
   `crates/quaffed/tests/adapter_containment.rs`, which fails on a `quaffed-*` dependency of the
   binary in neither its `ADAPTERS` nor its `ENGINE`.  The test in `languages.rs` fails if a
   language claims a file named by another's extensions; a front end that overrides `claims`
   beyond its extensions needs a test of its own that it claims no other language's files.
   Nothing else in the binary changes: every file is found among `LANGUAGES`, and every pattern
   is compiled for each.
9. List it, with the extensions that name its files, as a row of the table under _Which files_ in
   `docs/language.md`, with what only it does under a heading of its own there;
   `tests/language_guide.rs` fails until the table agrees with the help, which prints
   `LANGUAGES`.  Nothing else quaff says names a language, as `AGENTS.md` asks, so the rest of
   the help, the messages and the guide need no change.
10. Give it a corpus and an oracle for the edit invariants, by the checklist in `corpus.md`.
11. Answer `FrontEnd::editing` with the language's rules, its kinds named from the parser, and
    mark only a block's statements as lists.  Where the language has a rule for turning an edit
    into text that no field of `Editing` says - a separator that is a terminator, a block that
    needs more than its statements - add the field, answer it for every language, and ask it in
    `src/rewrite.rs` rather than writing the rule there: the test in `languages.rs` fails on any
    kind of the new language's spelled in the binary.
