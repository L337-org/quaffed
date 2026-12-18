# AGENTS.md

The shared instruction file for this repository.  Every assistant reads this one; `CLAUDE.md`
and `.github/copilot-instructions.md` are pointers to it.

**quaffed**, the QUAntiFied File EDitor, is an editing language for making mechanical code
changes structural rather than textual, with declared cardinality and assertions, so that an
edit either happens exactly as specified or does not happen at all.  The binary is `quaff`.
It is written in Rust and licensed GPL-3.0-or-later.

## Status

`architecture/` explains the design's intent, so that a change stays in keeping with it:
`architecture/principles.md` the principles every decision about the language cites;
`architecture/search.md` the command line, the search and the exit codes;
`architecture/encoding.md` how a file's encoding is decided and its bytes read;
`architecture/representation.md` the operation representation scripts are parsed into;
`architecture/script.md` the script language; `architecture/syntax.md` the arena a parsed file
becomes; `architecture/python.md` the Python adapter that builds it.  It never describes what is
not built, and it is not a record of everything that is.  A construct that parses but is not
built is refused with exit 5 by planning, and `crates/quaffed/src/run/plan.rs` holds the list.

**`docs/language.md` is the reference for users**: what `quaff` does, with examples and the
edge cases, for what is built.  **A change to anything a user can see - the command line, the
script language, what matches, what is printed, an exit code - updates it in the same pull
request**, adding to its _Peculiarities_ any edge case the change settles.  `architecture/` says
how and why; `docs/language.md` says what.

- **Do not implement features from a recollection of the design.**  When a piece of it settles,
  the intent a contributor needs lands in `architecture/` in the same change as the code, and
  that is what to build against.

## This repository is public

Everything committed becomes public history, so: no tracker issue key and no link into the internal
wiki or tracker in code, documentation, a commit message or a pull request description.  Describe
the work instead.  The shared hygiene check that CI runs fails on either.

## Read these before changing the matching area

| Before changing | Read |
|---|---|
| what a pattern means, what a capture is, what an edit may do, or what quaff says about any of them | [architecture/principles.md](architecture/principles.md), and cite the principle that settles the decision |
| `Cargo.toml`, `rust-toolchain.toml`, `rustfmt.toml`, anything under `crates/` structurally, or `.github/workflows/` | [architecture/workspace.md](architecture/workspace.md) |
| adding a workspace member | the checklist in [architecture/workspace.md](architecture/workspace.md) |
| `tools.toml`, `scripts/install-tools` or `.github/actions/install-tools`, or adding a verification tool or an apt package | [architecture/tools.md](architecture/tools.md) |
| `scripts/coverage`, `scripts/coverage-ratchet` or `.github/workflows/coverage.yaml` | the coverage ratchet section of [architecture/testing.md](architecture/testing.md) |
| `.github/workflows/random-properties.yaml`, or a property test's seed | the property tests section of [architecture/testing.md](architecture/testing.md) |
| an end-to-end test, or anything that changes what `quaff` prints or how it exits | the snapshot sections of [architecture/testing.md](architecture/testing.md) |
| an example in `docs/language.md`, or `crates/quaffed/tests/language_guide.rs` | the language guide's examples section of [architecture/testing.md](architecture/testing.md) |
| `crates/quaffed/src/help.rs`, `crates/quaffed/tests/help_examples.rs`, or `crates/quaffed/tests/shell/`, which it shares with the language guide's test | the help's examples section of [architecture/testing.md](architecture/testing.md) |
| a debug-only option in `crates/quaffed/src/cli.rs`, or a test that pauses a run or injects a fault | the pausing section of [architecture/testing.md](architecture/testing.md) |
| `crates/quaffed/src/`: the command line, discovery, matching or output | [architecture/search.md](architecture/search.md) |
| `crates/encoding/`: what a file's bytes are, Python's declared encodings or the codec tables, or `scripts/generate-codecs` | [architecture/encoding.md](architecture/encoding.md) |
| how a file's encoding is decided: `crates/quaffed/src/resolve.rs`, `src/workspace/`, `src/editorconfig.rs`, or `scripts/generate-declaration-cases` | [architecture/encoding.md](architecture/encoding.md) |
| `crates/quaffed/src/contents.rs`, or anything that reads a file | the discovery section of [architecture/search.md](architecture/search.md) |
| discovery's ignore rules, or `scripts/generate-ignore-cases` | the discovery section of [architecture/search.md](architecture/search.md) |
| `crates/representation/`: what a program means, the checker, or its lint configuration | [architecture/representation.md](architecture/representation.md) |
| `crates/script/`: the script language's operands, grammar, errors or locations | [architecture/script.md](architecture/script.md) |
| `crates/syntax/`: the arena a parsed file becomes, for every language | [architecture/syntax.md](architecture/syntax.md) |
| the front end every language implements: `crates/syntax/src/front.rs`, `crates/quaffed/src/languages.rs`, or adding a language | the front end and adding a language sections of [architecture/syntax.md](architecture/syntax.md) |
| `crates/python/`, or a `ruff_*` dependency or its version | [architecture/python.md](architecture/python.md) |
| `crates/python/tests/round_trip.rs`, or how the corpus is judged by the oracle | the round trip section of [architecture/corpus.md](architecture/corpus.md) |
| `corpus/`, `scripts/fetch-corpus` or `scripts/check-synthetic`, or adding Python to the synthetic corpus | the corpus sections of [architecture/corpus.md](architecture/corpus.md) |
| `crates/quaffed/tests/edit_invariants.rs`, `tests/edit_harness/` or `scripts/oracle-python`, or adding an editing operation or a language | the edit invariants section of [architecture/corpus.md](architecture/corpus.md) |
| `scripts/count-structural` or `crates/python/tests/real_world_matches.rs` | the structural counts section of [architecture/corpus.md](architecture/corpus.md) |
| `packaging/`, `scripts/build-deb`, `scripts/build-mac`, the package or release workflows, or a dependency the binary links | [architecture/release.md](architecture/release.md) |
| `scripts/test-deb`, `scripts/break-deb` or `packaging/deb/install-test/`, or adding a target distribution | the package install test section of [architecture/release.md](architecture/release.md) |
| `scripts/test-mac` or `scripts/break-mac` | the macOS archive's test section of [architecture/release.md](architecture/release.md) |
| `packaging/check-quaff` | both of those sections: each package's test runs it |
| `budgets.toml`, `scripts/budgets` or `scripts/break-budgets`, or a change that moves a budget | the budgets section of [architecture/performance.md](architecture/performance.md) |
| `crates/python/benches/`, `scripts/benchmarks`, `scripts/benchmark-gate`, `scripts/break-benchmarks` or `.github/workflows/benchmarks.yaml` | the benchmarks section of [architecture/performance.md](architecture/performance.md) |
| `scripts/record-measurements`, `.github/workflows/record-measurements.yaml` or `.github/workflows/catch-up-measurements.yaml`, or what is recorded to InfluxDB | the recording section of [architecture/performance.md](architecture/performance.md) |

## Commands

```bash
cargo build                                        # build
cargo run -- <args>                                # run quaff
cargo test --workspace --locked                    # all tests
cargo test --locked --test licence_headers         # one integration test file
cargo clippy --all-targets --locked -- -D warnings # lint, as CI runs it
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked --document-private-items # documentation warnings, as CI checks them
cargo fmt --all                                    # format
cargo fmt --all -- --check                         # format check, as CI runs it
scripts/install-tools --all                        # every verification tool, at its pinned version
python3.X scripts/fetch-corpus                     # the real-world corpus (3.X: the manifest's oracle)
python3.X scripts/check-synthetic                  # the oracle over the synthetic corpus
python3.X scripts/count-structural                 # CPython's counts of structural matches
scripts/build-deb --dev amd64                      # a development package (on amd64 Linux)
scripts/test-deb target/deb/quaffed_*.deb          # install and run it on each target distribution
scripts/build-mac --dev universal                  # a development archive (on a Mac)
scripts/test-mac target/mac/quaffed-*.tar.gz       # unpack it and run it on this Mac
scripts/budgets <quaff> --repeat 3                 # the budgets, on amd64 Linux (performance.md)
```

CI builds `--locked`, so a dependency change must commit `Cargo.lock` alongside `Cargo.toml`.

## Conventions

CI enforces the licence header on product source, `forbid(unsafe_code)`, `missing_docs` and
clippy pedantic; [architecture/workspace.md](architecture/workspace.md) has the header text
and the reasoning.  These are not enforced, so they are carried here:

- **A pedantic lint that is wrong here is relaxed in `[workspace.lints.clippy]`** with a
  reason, never with a scattered `#[allow]`.
- **One version, in the root `Cargo.toml`.**  Nothing else states it.
- **Every commit is signed off** (`git commit -s`) under the Developer Certificate of Origin; see
  `CONTRIBUTING.md`.
- **Write about structural search and editing, never about one language.**  The languages are
  listed in code, in `languages::LANGUAGES`, which the help prints; the language guide's table
  under _Which files_ is held to it by `tests/language_guide.rs`.  Anything only one language
  does is said as that language's.  A sentence that names Python as if it were the only language
  goes stale the day a second is added.  Messages, the help, the guide, the README and
  `architecture/` outside an adapter's own page are held to this by review.
- **Prose is British English in plain ASCII punctuation** - hyphens rather than dashes, straight
  quotes, three full stops rather than an ellipsis character - in documentation, comments,
  commit messages and pull request descriptions.

## Working economically

Waiting on long jobs and the tokens an assistant spends are what limit this project, so:

- **Before a push**: rustfmt, clippy, and the tests of the module changed, at their default case
  counts.  Then push, and let CI run the rest once.  No repeated or enlarged property runs, and no
  corpus or full-suite runs locally; ask before anything expected to take more than about two
  minutes.
- **A review point is answered by reasoning.**  Run an experiment only for a claimed defect.
  Every point still gets its answer, but one short reply can answer them all: what was fixed in
  which commit, and why the rest need no change.
- **A fix that has not converged after a couple of attempts stops**, and what is known goes to
  the owner, rather than more attempts.  An edge case not needed now is recorded as designed but
  unbuilt work in the tracker, not built into the change.
- **One pull request per story**, unless the owner decides a large one is built as dev branches
  onto a feature branch.
- **Sessions are short**: compact between phases of a long pull request, and start a new session
  for a new story.  A session that will end mid-story leaves a short handover comment on the
  story in the tracker - the branch and pull request, what is done, the next step, what waits on
  the owner, and what was tried and ruled out - and the next session reads that, this file and
  `git log`, then only what the work needs.

<!-- BEGIN GENERATED -->
## Read these when they apply

- Read `.agents/policy/review-context.md` always - these apply to every activity.
- Read `.agents/policy/testing.md` when writing or running tests, or adding behaviour that needs them.
- Read `.agents/policy/architecture.md` when changing module structure, public surface, docstrings, generated files, deprecation, or log levels.

<!-- END GENERATED -->
