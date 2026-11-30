# The operation representation

`crates/representation`, the `quaffed-representation` crate: what a quaff program means, as
operations, with no syntax left in it.  The DSL parser and the command line both produce a
`Program`; the engine consumes nothing else.  So the surface syntax can change without the engine
noticing, and a script's meaning lives in one place.

## Where things live

- `src/program.rs`: `Program`, `Statement` (`Find`, `Act`, `Assert`), `Query`, `Operand`,
  `TextPattern`, `Action`, `Expectation` and `Count`.
- `src/glob.rs`: `Glob`, what `in` and `where` compare with.  A `where` test's quoted operand is
  `Operand::Glob`.
- `src/span.rs`: `Span` and `Spanned<T>`; every node carries the source and byte range it was
  written at.
- `src/check.rs`: `check` and `first_outside_mvp`.

## The rules it carries

- **The operand's kind is the matching mode** - `Text` for a quoted operand, `Pattern` for a
  backticked one - never a separate flag that could disagree with it.
- **No parser.**  A structural pattern is carried as written; the engine compiles it through the
  front end for each file's language.
- **A `Glob` knows nothing of segments**: a path's and a string's differ, and only the engine
  knows which it compares.
- **Identity ignores position.**  `Spanned`'s equality and hashing look only at the node, so two
  statements that parse the same are the same wherever they were written.
- **Assertion blocks are built in one place.**  `Program::push` joins an `Assert` to an `Assert`
  it follows and keeps an equal expectation once; an action between two runs keeps them apart.
  `Program`'s statements are private, read through `body()`, so nothing can append any other way.
- **The checker** refuses an edit with no `expect`, and an `expect` on an edit whose target is a
  node already bound.  `first_outside_mvp` is the one answer to whether a program is inside the
  MVP subset; what it finds is an unknown statement, with an exit code of its own.
- **Determinism.**  Every collection is a `Vec` in source order.  `clippy.toml` forbids `HashMap`
  and `HashSet` in this crate, and `tests/disallowed_types.rs` shows the lint firing.
- **Additive only.**  Every enum is `non_exhaustive`, so a construct outside the MVP joins as a new
  variant.  `Operand::Bound` exists for the checker's bound-target rule though no MVP syntax
  produces it, and `first_outside_mvp` reports it.

## Checklist: adding a construct

1. Add the variant or field here, `non_exhaustive` if it is an enum or a struct others build.
2. Decide whether it is inside the MVP subset, and if not, make `first_outside_mvp` report it.
3. Add any rule it brings to `check`, with a test of the refusal and its span.
4. Update this page in the same change.
