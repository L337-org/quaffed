# Workspace and toolchain

The Cargo workspace's layout, what pins what, and the conventions enforced mechanically.  Each
member's design is in its own note, named in the layout below.

## Layout

```
.
├── Cargo.toml            # the workspace: members, the one version, shared lints
├── Cargo.lock            # committed
├── rust-toolchain.toml
├── rustfmt.toml
├── tools.toml            # the verification tools' versions; see tools.md
├── packaging/            # see release.md
│   ├── check-quaff       # what every package's test asks of an installed quaff
│   ├── deb/              # the packages' copyright file
│   │   └── install-test/ # the install test's distributions and in-container check
│   └── mac/              # the licence text only the macOS archive has to carry
├── scripts/
│   ├── install-tools     # installs from tools.toml; see tools.md
│   ├── build-deb         # see release.md
│   ├── test-deb          # installs and runs a package on each target distribution; see release.md
│   ├── break-deb         # shows test-deb fails on a broken package; see release.md
│   ├── build-mac         # see release.md
│   ├── test-mac          # unpacks and runs a macOS archive; see release.md
│   ├── break-mac         # shows test-mac fails on a broken archive; see release.md
│   ├── fetch-corpus      # the real-world corpus and the oracle; see corpus.md
│   ├── check-synthetic   # the oracle over the synthetic corpus; see corpus.md
│   ├── generate-codecs   # the codec tables; see encoding.md
│   ├── generate-declaration-cases # git's and EditorConfig's answers; see encoding.md
│   └── workspace-version # see release.md
├── crates/
│   ├── quaffed/          # the `quaff` binary; see search.md
│   │   └── tests/        # integration tests, one file per concern
│   ├── encoding/         # quaffed-encoding: a file's bytes, declared encodings; see encoding.md
│   ├── python/           # quaffed-python: the Python adapter, alone naming Ruff; see python.md
│   ├── representation/   # quaffed-representation: what a program means; see representation.md
│   ├── script/           # quaffed-script: the script language; see script.md
│   └── syntax/           # quaffed-syntax: the arena a parsed file becomes; see syntax.md
├── corpus/
│   ├── synthetic/        # the synthetic Python corpus, checked in; see corpus.md
│   └── real-world.toml   # pins the fetched real-world corpus; see corpus.md
└── architecture/         # detail notes, each routed from AGENTS.md
```

**Why the members are split:**

- `quaffed-encoding`, so the binary reads declared encodings without linking the Python adapter,
  and Ruff with it.
- `quaffed-representation`, so its lint configuration - no hash maps or sets - applies to it
  alone, and it depends on no parser.
- `quaffed-syntax` depends on no parser, so the engine reads one shape whichever parser built it,
  and reaches every language through the one front end it defines.
- `quaffed-python` is the one crate allowed a `ruff_*` dependency, so Ruff's API changes stop
  there (`ruff_containment`).

`members = ["crates/*"]` picks up a new member without an edit.  **`publish = false`** on every
member, because an accidental `cargo publish` cannot be undone.

## The version

One version, in the root `Cargo.toml` (`AGENTS.md`).  Code reads it with
`env!("CARGO_PKG_VERSION")`.  It names the release the work in progress is for, and is bumped when
work for a new release starts.

## The toolchain

`rust-toolchain.toml` pins Rust for rustup and CI.  **A toolchain file only binds rustup**: a Rust
installed another way ignores it, so check `rustc --version` against the file.

`rust-version` (the minimum supported Rust) is the pinned minor version, because no older one is
tested.

### Checklist: upgrading the toolchain

1. Change `channel` in `rust-toolchain.toml` and `rust-version` in the root `Cargo.toml`
   together, then build, test, and run clippy and the documentation build.  Fix new lints, or
   allow them with a reason in `[workspace.lints]`.
2. **Check whether the new stable accepts condition coverage** (an older one rejects it as
   *unknown codegen option*):

   ```bash
   RUSTFLAGS=-Ccoverage-options=condition cargo llvm-cov --workspace --no-report
   ```

   If it builds, move condition coverage into the gate (`testing.md`, the coverage ratchet):
   1. in `scripts/coverage`, build the `stable` run with that flag, report it with `--branch`,
      and remove the `condition` mode;
   2. in `scripts/coverage-ratchet`, read `conditions` from the stable summary and give it a
      floor in `FLOORS`, a little below where it stands;
   3. in `.github/workflows/coverage.yaml`, remove `condition` from the matrix and its install
      step;
   4. remove `nightly-coverage` from `tools.toml`;
   5. update the coverage ratchet section of `testing.md`.
3. Update anything else that names the old version.

## Lints and formatting

CI denies warnings, so every lint below at warn fails CI.  Relaxing a pedantic lint: `AGENTS.md`.

- **`unsafe_code = "forbid"`.**  Relaxing it is a decision to record, not a local `allow`.
- **`missing_docs`.**  Every public item has a doc comment following rustdoc's conventions, with
  `# Errors` and `# Panics` sections where they apply.
- **`clippy::pedantic`.**
- **rustfmt's defaults** settle formatting (`rustfmt.toml`).
- **rustdoc's warnings**, a broken doc link among them, are denied too, in private items'
  documentation as well as public.

## Licence headers

Every `.rs` file under a member's `src/` opens with exactly:

```rust
// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Gavin Lucas
```

The year is the year the project started and is never updated.  Tests, benches and build scripts
carry no header, and vendored code keeps its own.  Enforced by `licence_headers`.

## CI

Each workflow's header says what it does.  `premerge.yaml` runs on every pull request and push to
`main`, and each job's name and comments say what it checks.  The reasoning for the others is in
`release.md` (`package.yaml`, `release.yaml`), `performance.md` (`benchmarks.yaml`,
`record-measurements.yaml`, `catch-up-measurements.yaml`) and `testing.md` (`coverage.yaml`,
`random-properties.yaml`).

**Every job must be a required status check on `main`.**  Adding, renaming or removing one updates
the `main` ruleset in the same change, or the branch waits on a check that never reports, or a new
job gates nothing.  What the other branches' rulesets require is in their settings.  The
exceptions on `main`:

- the review, which is advisory and does not approve the pull request;
- `Announce to Slack`, which runs only when a pull request opens, so never reports on a later push;
- the two `Benchmarks` jobs, whose alerts and refusals are for the reviewer to weigh
  (`performance.md`, under the benchmarks).

### macOS on other branches

macOS runners are scarce, so a pull request into another branch than `main` runs the package
workflow's macOS archive jobs but not `Test (macos-latest)`, which the `Test` job's matrix leaves
out.  The archive's test runs the shipped binary's searches and edits (`release.md`), so
`write.rs`'s macOS code is still exercised there; the full suite on macOS runs on every pull
request into `main` and every push to it.  To run it on a branch before that:

```bash
gh workflow run premerge.yaml --ref <branch>
```

or **Run workflow** on the workflow's page.  Its result is tied to the branch's head commit, so it
shows on a pull request at that commit.

### Failed runs are posted to Slack

`report-failures.yaml` posts a failed run of the workflows it names, through the shared reporter.
A run started by hand is left out, because whoever started it is watching.  To add a workflow that
runs on a schedule, a push, a release, a pull request or another workflow's run:

1. Give it a `name:`, and every job a `timeout-minutes:` (a job calling a reusable workflow
   cannot take one).
2. Add its `name:` to the `workflows:` list in `report-failures.yaml`, exactly as written; the
   repository hygiene check enforces the list.
3. If its trigger is not in that file's `events`, add it there, or its failures are not posted.

A run whose only unfinished jobs got no hosted runner is started again, as many times as `attempts:`
in `report-failures.yaml` allows, before it is posted, through the shared re-run workflow, whose
README says which runs that covers.

**Accepted limitation:** a failed post is only a failed *Report failures* run, so a dead
`SLACK_BOT_TOKEN` shows as an absence of posts.

`announce-pull-requests.yaml` posts pull requests through the shared announcer.
`SLACK_BOT_TOKEN` must also be a Dependabot secret, or Dependabot's are not announced.

### Shared CI

`uses: L337-org/github-workflows` runs the organisation's public shared workflows at the
major-version tag named.  That repository's README says what they do and how to run the hygiene
check locally.  When this repository asks for a review is in the header of `code-review.yaml`.

## Checklist: adding a workspace member

1. Create `crates/<name>/Cargo.toml` inheriting `version`, `edition`, `rust-version`, `license`,
   `repository` and `authors` from the workspace, with `publish = false` and
   `[lints] workspace = true`.
2. Give every file under its `src/` the licence header; `licence_headers` picks the new member up
   by itself.
3. Add it to the layout above and say what it owns.
4. If it changes which crate a reader should look in before changing something, add the row to the
   table in `AGENTS.md`.
