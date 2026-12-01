# The Python adapter

`crates/python`, the `quaffed-python` crate: Python source through Ruff's parser, in quaff's own
terms.  **It is the only crate that may name a `ruff_*` type**, so that a Ruff upgrade, which
Ruff warns "will have frequent breaking changes", is absorbed here and reaches nothing else.
`crates/quaffed/tests/ruff_containment.rs` fails naming any other member that depends on a
`ruff_*` crate.

## What it offers

`src/lib.rs` lists the public surface.

- **`Python`** (`src/front.rs`): the `FrontEnd` (`syntax.md`), with the coding line and decoding
  from `quaffed-encoding`.  `PatternError` and `RewriteError` stay in this crate and cross as a
  `CompileError` of message and place; `quaffed-encoding`'s Python `Refusal` crosses as a
  `Refused` with its message, its coding line as a `Declared` named "coding line".
- **`EDITING`** (`src/front.rs`): Python's `Editing`, its rules in its doc comment, its kinds
  named from Ruff's `NodeKind`, never spelled.
- **`parse_module`**, **`parse_expression`**, **`parse_ipython`** (`src/parse.rs`): an arena of
  language `PYTHON`, built in one walk of Ruff's tree (`build`), or `ParseError::Invalid` with
  Ruff's message verbatim, or `ParseError::TooLong`.  Never a partial arena.  They take text:
  decoding is `quaffed-encoding`'s (`encoding.md`), so the adapter and a textual search read a
  file's bytes the same way.
- **`compile_pattern`** and **`compile_rewrite`**: below.
- **`lex`**, **`token_kinds`**, **`code_tokens`** and **`escaped`** (`src/lex.rs`): what a rewrite
  needs of the text that the arena leaves out, from Ruff's lexer, so that the engine never names
  a token kind.
- **`kinds_in_module`**, **`kinds_in_expression`**, **`kinds_in_ipython`** and **`all_kinds`**:
  read by the synthetic corpus's coverage check (`corpus.md`).
- **`Kind`**, re-exported from `quaffed-syntax`, so nothing outside sees Ruff's enum.

## Patterns

`compile_pattern` (`src/pattern.rs`) keeps the hole rules of `script.md` and the limits of
`syntax.md`.  The module comment gives its two stages (claim every hole as a placeholder, then
let the grammar decide), and the doc comments of `compile_pattern`, `PatternError`,
`node_spanning`, `BARE_LIST` and `starred_where_refused` give the mechanism.  A change must keep:

- **A hole is a node of its own.**  A placeholder no node spans, or only a string's literal text
  spans, is literal text: it is put back as written and the pattern parsed again.  `x$a` is put
  back and fails to parse; `import a.$m` is refused (`PatternError::InsideAName`).
- **An error is placed in the pattern as written**, not in the text with placeholders, as a byte
  offset left out of its message (`PatternError::offset`): the caller places it in its reader's
  terms.

Decisions:

- **A decorator alone** is parsed with `DECORATED` after it and lifted out (`Arena::lifted`,
  `syntax.md`); an error is still the pattern's own.  Only one: a definition's decorators are not
  marked as a list, so a run could not be kept to one definition's
  (`PatternError::SeveralDecorators`).  A rewrite template may be a decorator alone too.
- **A dict's entry is quaff's own kind, `DictItem`** (`src/kinds.rs`, `DICT_ITEM` says why).
  `src/parse.rs` enters one round each entry over `dict_item_range`, and `src/lists.rs` lists a
  dict's entries over the same ranges: the two must agree.  A hole for an entry is starred with
  `**` (`starred_where_refused`), in a template too, where a site's name is found after its star.
  Entries are not keyed, since a dict keeps its order in Python.
- **A keyword argument with its name written is keyed** (`src/parse.rs`), since Python gives its
  place no meaning; `**mapping` keeps its place.  A hole after one is starred with `*`
  (`starred_where_refused`).  Two sequences with only found items between them are refused as
  together (`PatternError::SequencesTogether`, `across_key`), and a name shared with a found item
  holding a sequence as `PatternError::SharedWithKey`, as `syntax.md`'s *Adding a language*
  asks.
- **A `/` or a bare `*` among parameters is a divider** (`dividers` in `src/parse.rs`), which a
  sequence takes at its edge (`syntax.md`), since Ruff's tree holds the parameters on each side
  of one as a field of its own and a pattern that does not spell it should still reach them.  A
  `*` before a name is that parameter's, inside its range.
- **What a hole that may be empty leaves out is asked of Python's parser** (`leaving_out` in
  `src/pattern.rs`): the hole is cut from the pattern, with the separator beside it where it is
  an item of a list whose separators on either side are alike (`alike_separators`), and the
  rest parsed: a comparison's operators may differ, and leaving one out would change which
  joins what is left.  The same tree less the hole makes it an item
  (`Pattern::is_item`) or a plain hole; the same tree less the node around it that held only
  holes marks that node as vanishing (`Pattern::vanishes`), as a class's brackets do, since
  `class C():` is `class C:`; anything else refuses it (`PatternError::CannotBeLeftOut`).  No
  kind is named for it.  A rewrite's code site is judged the same way (`Cutting::site` in
  `src/rewrite.rs`), so that one whose name captured nothing takes its separator, the layout and
  a comma before it, or the brackets round it, with it (`Rewrite::without`); one whose name may
  capture nothing and that the code cannot do without is refused when the rewrite is compiled
  (`RewriteError::CannotBeLeftOut`).
- **Which places are lists is Python's** (`lists` in `src/lists.rs` names them).  A list follows
  the tree's shape, which is CPython's: a comparison's operands are a list, a sum's are not.  Not
  flattening a nested chain, because that would change what every pattern over it matches.
- **Sequence placement is checked at compile time** (`PatternError::NotInAList`,
  `PatternError::SequencesTogether`) from a parse of the pattern's own text, so the arena and the
  matcher are unchanged; the engine's own refusal of two sequences together in a run of
  statements (`syntax.md`) stays as its guard.

## Rewrites

`compile_rewrite` (`src/rewrite.rs`) checks the `with` side of a structural `replace` against the
compiled pattern and gives each **site**, where a captured name is written and whether in code or
in a literal.  The module comment gives the rules for each site; the doc comment lists the
refusals.  A change must keep:

- **Both sides claim alike.**  It claims every `$` and substitutes placeholders exactly as
  `compile_pattern` does, so both agree on where a `$` lands, but reads **Ruff's tokens** to
  decide, since comments are not in the arena.
- **`${name}` is accepted in code** too, though a name there cannot run into text, so that one
  spelling means one thing everywhere.
- **A `$` before a name with a letter outside ASCII is refused** (`non_ascii_name`), in a
  pattern where Python reads it as code and in a template wherever it stands, rather than left as
  text Python then refuses at the `$`: a hole's name is ASCII (`script.md`), and Python would
  read `$aé` as one identifier.
- **A name runs to the end of its letters, digits and `_`, whatever is bound**, and one that runs
  on into a letter outside ASCII is refused, as above.  Not the longest bound name,
  because then a typo or a forgotten binding would write something silently.
- **Anything else after a `$` that is a name or a brace is an error**, never literal text, so that
  a value filter can be added later without changing what any working script means.
- **A template with no code compiles** (`Rewrite::has_code`): it deletes what matched.  What that
  takes from the file around a match, whether an interpolated value keeps the literal one token of
  its kind, and whether the file still parses are the edit's to check.

## Statements outside what they need

`misplaced` (`src/scope.rs`) finds what Python's compiler refuses outside the construct it needs;
the module comment lists the rules and where they bend.  It walks Ruff's tree itself because
Ruff's parser accepts all of them and Ruff's semantic checker needs a context the caller keeps.
The edit uses it to refuse code it would leave with one out of place.  It covers only these:
other code the compiler refuses, such as a `nonlocal` with no binding, is not checked.

## What a match compares

**The arena keeps Ruff's tokens less those that carry no meaning in Python, judged by whether
CPython's tree records them.**  `docs/language.md` says which take no part; in `src/parse.rs`,
`add_tokens` and `Layout` drop them, and each case has a function whose doc comment gives it
(`redundant_parentheses`, `pattern_parentheses`, `own_parentheses`, `trailing_comma`,
`statement_parentheses`, `empty_class_arguments`, `self_documenting`).  What changes the tree
stays: an empty tuple's parentheses, a class pattern's argument brackets, and a one-element
tuple's comma (`lone_comma`).

- **An empty sequence pattern's brackets compare by a fixed text**, so `case ():` and `case []:`
  compare alike.  Not a value on the node, because that would break the arena's rule that a
  kind's nodes all have one or none do.
- **Where Ruff's tree does not say, the tokens decide**: it records a tuple's brackets but not a
  sequence pattern's (`own_brackets`), and its `parentheses_iterator` stops at the parent's end,
  which a value pattern shares with its expression (`pattern_parentheses`).
- **Only statement lists are marked as lists** (`build`), as `syntax.md` asks.

## The kind list is held to Ruff's enum by the compiler

Ruff's `NodeKind` offers no list of its variants, so `src/kinds.rs` writes it once in a macro that
builds both the list and a `match` from `NodeKind` with no catch-all arm.  A kind Ruff adds is a
non-exhaustive match until it is listed, and a name Ruff does not have fails to resolve.

## Ruff quirks it absorbs

Each quirk is pinned by a test that fails when an upgrade fixes it, which says to delete the
workaround.

- **A format spec is invisible to Ruff's walk.**  `InterpolatedElement::visit_source_order` never
  enters the `InterpolatedStringFormatSpec` node, so `build` in `src/parse.rs` walks such an
  element's children itself.  Pinned by `ruffs_walk_still_skips_the_format_spec`.

## Pins

`ruff_python_ast`, `ruff_python_parser` and `ruff_text_size` are pinned with `=` in this crate's
`Cargo.toml`, so an upgrade is deliberate work here, never a lock-file refresh.  **The three move
together**: `ruff_python_parser` depends on `ruff_python_ast` at its own version, so bumping one
alone fails to compile with two copies of `ruff_python_ast`.  `.github/dependabot.yml` groups them
for this reason; a pull request from that group starts the checklist below, not a merge on green.

## Checklist: upgrading Ruff

1. **Read the changelog** of the three crates between the two versions, for changes to node
   kinds, ranges, tokens and the parser's modes.
2. **Bump the pin.**  Change all three `=` pins together; `ruff_containment.rs` fails if any is
   not exact, or the three differ.
3. **Fix the adapter.**
   - A new or renamed kind fails the kind list's `match`: list it in `src/kinds.rs` and update the
     count and indices in `every_kind_is_listed_once_by_ruffs_name`.
   - Run `cargo test -p quaffed-python`.  A kind the synthetic corpus does not produce fails its
     coverage check: add Python that produces it (`corpus.md`).  A change in where Ruff's root
     starts or ends fails `ruffs_root_spans_the_text_but_blank_lines_before_an_expression`.
   - A new field holding a list of nodes (a `Vec`, `ThinVec` or boxed slice of them) goes in
     `src/lists.rs` if its items can stand one after another with only a separator between them,
     with a case in `a_sequence_stands_only_as_items_of_a_list` (`tests/matching.rs`); otherwise
     a sequence hole there is refused, which is the safe default.
4. **Run the round trip and the CPython oracle** over the real-world corpus, as the Real-world
   corpus CI job does (`corpus.md`): `scripts/fetch-corpus` with the oracle's Python, the round
   trip, then `scripts/count-structural` and `real_world_matches.rs`.
5. **Check the quirks.**  Delete the workaround a failing quirk test names.  Record any new quirk
   here, with a test of its own.
6. **Record what changed**: in the commit message, what moved in Ruff and what the adapter did;
   on this page, only what a later change must know.
