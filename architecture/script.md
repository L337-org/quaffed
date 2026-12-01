# The script language

`crates/script`, the `quaffed-script` crate: the quaff script language for the MVP subset, from
text to the operation representation (`representation.md`).  `parse_source` (`src/lib.rs`)
appends one source's statements to a `Program`.  Every source, inline text included, goes through
the same parser; inline text is never split on `;` first, because an operand may contain one.
What each construct means to a user, and the grammar a user writes, are `docs/language.md`'s.

## Operands (`src/lexer.rs`)

A double-quoted operand is text; a backticked one is a pattern in the target language.
**Nothing inside either is escaped**: an operand that holds its own delimiter is fenced with a
longer run of it instead.  The fencing rules are the `src/lexer.rs` module comment.

**Holes in a pattern.**  A hole is quaff's syntax, not the target language's, so its name is
ASCII letters, digits and `_`, not starting with a digit, as a name is everywhere in a script,
whatever language the pattern is in (`quaffed_syntax::hole_name_len`, which every adapter claims
names with).  `$name` binds one node, `$_` is one node bound to nothing, `$name...` a
sequence of one or more nodes, and `$...` such a sequence bound to nothing.  None of these ever
matches nothing.  With `~` after the `$` - `$~name`, `$~_`, `$~name...`, `$~...` - a hole may
also match nothing (`Hole::may_be_empty`), so that the spelling shows it (principle 10): zero or
one node, or zero or more.  It takes something where it can, left to right, and nothing only
where it must, so a `~` added to a working pattern adds matches and changes no capture.  A
rewrite and a `where` name it `$name`, without `~`, which is refused there; between quoted text
pieces it is textual capture, refused with exit 5 as `$name` there is.  Whether a `$name` is a hole is the target language's grammar's to decide: in code it is
a hole, in a string literal or a comment it is text.  Where they are holes, these are refused:

- `$_...`, since `$...` already spells it, and `$~_...`, since `$~...` does;
- one name used both for one node and for a sequence;
- a sequence hole at the start or end of a run of statements, which nothing would bound, and a
  hole that may be empty there, whose every match would be found again without it;
- a hole that may be empty where the code cannot do without it, such as `$t = $~v`, since it
  would never match nothing;
- a sequence hole anywhere but as items of a list, as the language's grammar decides, since in a
  place that holds one node it would take whatever follows it there too;
- two sequence holes together in one list, since nothing says how many items each takes; only
  items found by their names, and holes for one node that may be empty, may stand between them
  and still count as together, since those divide nothing;
- a name used both in an item found by its name that holds a sequence and in an item before it;
- a pattern whose search could grow faster than the square of a block's or list's length
  (`syntax.md` says which);
- a pattern with no code, or with nothing but holes.

The script parser carries a pattern as written; the language adapter compiles it and enforces
these (`python.md` for Python, `syntax.md` for the engine's limits).

**A string literal in a pattern matches by its content** as written between its delimiters, the
same content a `where` comparison uses, so a script need not spell any one language's quoting.
A decoded value is never compared: escapes would become characters that are not in the file, and
an interpolated string cannot be decoded.

## Statements (`src/parser.rs`)

The parser's own rules:

- **A `find` with an `expect` is an assertion**; consecutive ones form one block (`Program::push`).
- **Clauses come in one order** - `in`, `where`, `expect` - each at most once (`CLAUSE_ORDER`);
  one out of order or repeated is an error naming it.
- **Textual operations are spelled textually.**  `replace string` takes quoted operands and
  `replace` backticked ones; a mismatch is an error, never a guess.  `delete` takes only a
  backticked pattern: there is no textual delete.
- **An edit without an `expect` parses**, and the representation's checker refuses it, so the
  rule holds however a program was built.
- **A backticked operand takes no `$^`, `^` or `$`**: a pattern is already anchored by its shape.
  A replacement takes no anchors, since it only writes text, and may be empty, to delete text
  (`OperandUse`).

## Globs

`in` and `where` take a **glob**: quoted pieces, which are literal, and wildcard markers between
them.  The lexer reads the markers only outside operands, so nothing inside quotes is ever
special.  The parser builds a `Glob` (`representation.md`) in `glob`.

- **What may appear depends on what is compared** (`GlobUse`).  A path (`in`, `FILE`) has no
  lines, so `^`, `$` and `$^` are errors there; a metavariable's value takes all three.  `FILE`
  with a backticked operand is an error: a path is not code.
- **Alternatives are quoted as everything literal is.**  Bare text inside `{}` is an error, so a
  shell that strips quotes (PowerShell 5.1 strips every `"`) leaves a script that fails to parse
  rather than one that means something else.
- **A wildcard after a `find` or `replace` operand is an error**: an operand is matched exactly.

What a segment is - a path's directory name, a string's line - is the engine's to decide, since
only it knows which it is comparing (`search.md`, _Scope and filters_).

## Errors

A `ParseError` is **malformed** (exit 3: fix the script) or **unknown** (exit 5: a statement or
construct this build does not have, named).  Nothing outside the MVP is parsed and ignored.
Unknown here:

| construct | why |
| --- | --- |
| any word in statement position other than `find`, `replace`, `delete` | a statement this build does not have, a misspelt one included |
| a standalone `expect` | assertions go on the `find` they count |
| a metavariable between quoted pieces | textual capture |
| `${name\|...}` in a backticked replacement | a value filter |
| `as`, `reject`, `in $set`, `ENCLOSING`, `LANGUAGE`, `where ... in [...]`, `expect any <set>`, `expect applicable`, `expect no` | constructs outside the MVP |

**Text straight after an operand's closing delimiter** is reported at that delimiter, advising a
longer fence, because it is almost always an operand that held its own delimiter.

**Locations** are `src/location.rs`.  The command line (`crates/quaffed/src/run/sources.rs`)
drops a leading byte-order mark, so the parser never sees one.

## Running a script

The command line parses every source into one `Program` and runs the checker; planning
(`crates/quaffed/src/run/plan.rs`) then refuses, exit 5 where it was written, what it has no
behaviour for, and `plan.rs` holds that list.  Planning turns `delete` into a structural
`replace` with an empty rewrite, so it has no behaviour of its own.  The phases, editing and
exit codes are `search.md`'s.

## Properties

`tests/properties.rs` holds the language's properties over generated input; its module comment
lists them.

## Checklist: adding a statement or clause

1. Add it to the representation first (`representation.md`'s checklist).
2. Parse it in `src/parser.rs`, removing it from `NOT_IN_THIS_BUILD` or the matching list.
3. Add unit tests for the form and for each way it can be malformed, with what each says.
4. Extend the statement generator in `tests/properties.rs` so layout invariance covers it.
5. When it becomes runnable, remove its refusal from `steps` in `crates/quaffed/src/run/plan.rs`
   and add an end-to-end test that runs it.
6. Update this page, `search.md` where it changes the output or the exit codes, and
   `docs/language.md`, in the same change.
