# Tests

How quaffed's behaviour is held by its tests: end-to-end snapshots of what `quaff` prints, the
language guide's and the help's examples run against the build, the cost check's corpus, the
property tests' seeds, and the coverage ratchet.

## End-to-end tests and snapshots

`crates/quaffed/tests/end_to_end.rs` runs the built `quaff` in a throwaway project and snapshots
its exit status, standard output and standard error with `insta` and `insta-cmd`; its module
comment says how.  **Every diagnostic `quaff` can print, and `--help`, has a snapshot.**

- The version is filtered out as `[VERSION]` (`assert_quaff_snapshot!`), and
  `the_version_it_reports_is_the_workspace_version` checks the real value.
- The environment is cleared but for `LLVM_PROFILE_FILE` (`Project::quaff`).  Pass relative
  paths: the snapshot records them.

### Adding an end-to-end test

1. Build the project with `Project::new(&[(path, content), ...])`.
2. Run `assert_quaff_snapshot!(project.quaff(&[args...]))`.
3. Check the files left behind: `project.assert_unchanged()` for anything that must not edit
   (it compares content, permission bits and link targets, so it is Unix-only), and assertions
   on the edited content for anything that must.
4. Run `cargo insta test`, read the new snapshot in `cargo insta review`, and accept it only if it
   says what `quaff` should say.  A snapshot accepted unread asserts whatever the code printed.
5. Commit the `.snap` file with the test.

### Pausing a run, or injecting a fault, from a test

A case that needs something to happen inside a run, such as a file changed between its read and
its write, is driven through **an option only a debug build has**, gathered in `cli::Hooks`
(whose doc comments describe each).  Not a timed race, which fails on a loaded runner; not an
environment variable, which an inherited environment can switch on unnoticed.  `quaff_while` in
`end_to_end.rs` runs a closure during `--debug-pause-before-write`.

To add another:

1. Add a field to `cli::Hooks` and the option's name as a constant, both under
   `#[cfg(debug_assertions)]`, so a release build has neither and refuses the option as unknown.
   Name it `--debug-...`, and keep it out of `--help`.
2. Parse it in `cli::parse` under the same `cfg`, and add its value to `UsageError::MissingValue`
   if it takes one.  Add it to the package install test's check (`release.md`), which fails
   unless the shipped binary refuses it as unknown.  That is the guard, not a test of a
   `cargo test` build, which checks a different binary built with that run's profile.
3. Act on it under the same `cfg`.  A hook that waits gives up after a bounded time with an
   error, so a test that never releases it fails rather than hangs.
4. Mark every test that uses it `#[cfg(debug_assertions)]`, so a test build without debug
   assertions does not pass the option to a binary that refuses it.  Snapshot with
   `insta::assert_snapshot!`, since `assert_quaff_snapshot!` cannot run a closure mid-run, and
   keep any path the test adds out of the snapshot.

**A test calling a run's functions in process** may instead use a `#[cfg(test)]` hook in the code
it tests: `with_threads_refused_from` (`src/run/parallel.rs`), `meeting` (`src/run/execute.rs`).
Such a hook must leave every other test alone, since tests run at once in one process - key it to
the test's own thread or directory - and must be undone however the test ends, a failed assertion
included.  Where a debug option can drive the case end to end, use that instead: it tests the
binary that ships.

### Reviewing a changed snapshot

`cargo insta test` writes a changed result as `.snap.new`; `cargo insta review` accepts or rejects
each, and `cargo insta reject` drops them all.  CI fails on a changed or new snapshot, and runs
`cargo insta test --workspace --check --unreferenced=reject` so a snapshot no test produces fails.
`cargo test --locked` runs separately, because `cargo insta test` cannot take `--locked`.

## The language guide's examples

`crates/quaffed/tests/language_guide.rs` runs every example in `docs/language.md` against the
built `quaff`.  **The guide is the expected output**, so there is no snapshot to accept: a change
that alters an example's output changes the guide, or the code, in the same pull request.  Run it
with `cargo test --locked --test language_guide`.

How the guide is read:

- **An example is a fenced block whose first line starts `$ `.**  It may hold several commands,
  each followed by its output; a command runs on while a quote is open.  Each command must be
  `quaff`, split into words as a POSIX shell splits them but never given to a shell: anything a
  shell would expand, such as `$` in double quotes or `*` outside quotes, fails as uncheckable.
  Escape it, `\$`, or use single quotes.
- **The output is both streams as one**, in the order written, then `[exit N]` as the last line;
  without it the status must be 0.
- **Compared exactly**, trailing spaces included, except that the
  `1 text-tier file not searched for structural patterns...` note is dropped where the example
  leaves it out, as the guide's own convention says.
- **The example project is the file blocks before the first `##` heading**: a fenced block with a
  language whose first line is `# PATH`, a label not part of the file.  The path has no space and
  holds a `.`, so a block opening with a comment such as `# a note` is not taken for a file; so a
  file with no `.`, such as `Makefile`, cannot be shown.  Each command runs from the root of a
  fresh copy, with an empty `.git`, so no example sees another's edit.
- **A directive** - an HTML comment on the line before the block, such as
  `<!-- check: cwd src; with src/store.py, app.py -->` - applies to every command in the block.
  `cwd DIR` runs from that directory; `with PATH, ...` adds each file as most recently shown
  above, so what is checked is what the reader is shown.
- **`then PATH, ...`** says the first file block showing that path after the example is the file
  as the command leaves it, compared exactly.  It needs a block of one command.  A result block
  is not an input: a later `with` takes the file as last shown before its example.
- **What cannot be checked fails**: a command that is not `quaff` or that a shell would change, a
  block showing `[exit N]` with no command, a directive with no example after it or naming a file
  not shown, a `then` with no matching block, and a file block after the first `##` that no
  directive adds or shows as a result.
- **The table of languages under _Which files_ must match the help's `Structural patterns apply
  to` line**, row by row, since the help's comes from the list that decides a file's language.
  A guide with no such table fails.

### Adding an example to the guide

1. Write the command and paste what `quaff` printed, both streams, then `[exit N]` unless it is 0.
2. If it needs a file the example project does not have, show it in a block of its own, with a
   language and a `# PATH` first line (no space, and a `.`), and put `<!-- check: with PATH -->`
   on the line before the example.  A file shown again with the same path replaces it for later
   examples.
3. If it runs from a subdirectory, add `cwd DIR` to the directive.
4. If it edits a file and the guide says what the file then holds, show the whole file as left,
   in a block with the same `# PATH` line after the example, and add `then PATH`, rather than
   describing the result in a sentence nothing checks.
5. Run `cargo test --locked --test language_guide`.

## The help's examples

`crates/quaffed/tests/help_examples.rs` runs every example in `quaff --help`, read as the binary
prints it.  The help shows no output, so **every example must exit 0**, which for a script means
its assertions held.  Run it with `cargo test --locked --test help_examples`.

- The project is the files the help shows, in the format `read_help` documents; each example runs
  from the root of a fresh copy with an empty `.git`.
- An example is a `  $ ` line: `quaff` and its arguments, split as the guide's are, or `echo` of
  one word piped into `quaff` as its standard input.
- **Every form and statement in `MUST_SHOW` must appear in some example**, so dropping the last
  one fails.  A form or statement the build gains joins the list, with an example, in the same
  change.
- What cannot be run as written fails, as in the guide.

### Adding an example to the help

1. Add the `$ quaff ...` line under its heading in `crates/quaffed/src/help.rs`, with a line
   below it, indented six spaces, saying what it does.  It must exit 0 against the project the
   help shows; extend the project if needed, keeping it small.
2. If it shows a form or statement no other example does, add it to `MUST_SHOW`.
3. Run `cargo test --locked --test help_examples`, then `cargo insta test` for the help's
   snapshot, and read its diff before accepting it.

## The cost check's corpus

`the_cost_check_gives_the_corpus_its_recorded_verdicts` (`crates/syntax/src/matching.rs`) holds
`Pattern::costly` to a fixed corpus of generated patterns; its doc comment says what each snapshot
line records and how growth is judged.  The property
`no_accepted_pattern_costs_more_than_the_square` measures the same way over deeper generated
patterns, so a shape the corpus never holds is still met.  The targets are not worst cases:
passing is evidence, not proof, that what is accepted stays quadratic.

When changing the cost check or how the matcher searches a list:

1. Run `cargo insta test -p quaffed-syntax`.
2. If the corpus fails with "accepted, but its work grows faster than the square", or the growth
   property fails, the change accepts a pattern the matcher cannot search within the bound.  Find
   out whether the check miscounts or the matcher does more than the check assumes: measure the
   pattern's work at growing sizes, and again with comparing code left uncounted.  Fix whichever
   is at fault at its cause; never raise the bound in the test, and never single out the failing
   pattern's shape.
3. Read the snapshot's diff in `cargo insta review`.  Each changed line must be explained by the
   change: a newly accepted pattern by the rule that now accepts it, a newly refused one by the
   rule that refuses it, a change in work by the matcher change.
4. For a newly accepted shape whose cost the corpus's targets cannot show, add a named test with a
   target built to make every way fail, as `a_sequence_after_another_is_moved_by_both_their_stops`
   does, and check it fails without the change.
5. Accept the snapshot only once every changed line is explained.

## Property tests and their seeds

**Pull requests draw the same cases every run; the nightly run draws fresh ones.**  The `Test` job
in `premerge.yaml` and `scripts/coverage` fix proptest's seed, so a pull request fails only for
what it changed.  `random-properties.yaml` runs the workspace's tests nightly from new seeds and
posts a failure to Slack.  Proptest saves each failure in a regressions file and replays it first
on every later run; commit that file with the fix, so the failure stays a test.

To act on a nightly failure:

1. Read the failed run's log: the error names the round's `PROPTEST_RNG_SEED`.
2. Download its `proptest-regressions` artefact, and copy the line proptest added into the
   matching file: `crates/*/proptest-regressions/` for a test under `src/`, or the
   `.proptest-regressions` file beside the test file for one under `tests/`.
3. If the artefact is missing, `PROPTEST_RNG_SEED=<seed> cargo test --release -p <crate> <test>`
   draws the same cases again.
4. If the error says the round was still running, a case never finished, so proptest saved
   nothing.  The test to replay is the one the log says "has been running for over 60 seconds"
   and gives no result for.  Replay it as in step 3 with `PROPTEST_VERBOSE=2` and
   `-- --nocapture`, which prints each case before it runs, and hold the one that hangs with a
   named test.
5. Fix the cause, and commit the regressions line with the fix.

## The coverage ratchet

The **Coverage ratchet** job (`.github/workflows/coverage.yaml`) runs `scripts/coverage` and
`scripts/coverage-ratchet`, whose header describes both gates, the report on main, the
determinism check and the exit statuses.  **Every pull request is held to the same fixed bar,
whatever state main is in**; main is measured and reported, never gated.

- **The floors** are `FLOORS` and `NEW_CODE_FLOOR`/`NEW_CODE_ALLOWANCE` in
  `scripts/coverage-ratchet`.  The allowance lets a change of a line or two through, which a
  percentage alone would hold to 0% or 100%; the overall floor catches what allowances add up to.
- **New code is counted in lines, not regions**, because every `?` is a region, and an error
  branch no test can reach would otherwise fail a small change.
- **Condition coverage is reported only**, because it needs an unstable flag on the pinned
  nightly.  It joins `FLOORS` once the flag is stable; the toolchain-upgrade checklist in
  `workspace.md` checks that.
- **The measurement is deterministic**: the seed is fixed, and the pull request is measured twice
  on separate runners.  A difference means a non-deterministic test, in the file named.
- **A gate that cannot judge fails** rather than passes.

Raising a floor is a change of its own: set it in `scripts/coverage-ratchet` below where coverage
stands on main, and update the tests in `crates/quaffed/tests/coverage_ratchet.rs` whose figures
sit either side of it.

```bash
scripts/install-tools cargo-llvm-cov nightly-coverage   # once
LCOV=target/coverage.lcov scripts/coverage stable target/coverage-stable.json
scripts/coverage condition target/coverage-condition.json
git diff --unified=0 --find-renames main > target/changes.diff
scripts/coverage-ratchet --head-stable target/coverage-stable.json \
  --head-lcov target/coverage.lcov --diff target/changes.diff
```

To compare with another checkout, measure it the same way, giving its path as `scripts/coverage`'s
third argument, and pass the result as `--base-stable`.
