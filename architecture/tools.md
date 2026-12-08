# Verification tools

How the verification tools are pinned and installed, locally and in CI.

## The tool manifest

`cargo install` tools are not pinned by `Cargo.lock`, so every one is pinned in **`tools.toml`**,
to an exact version or to `locked:CRATE`, and **`scripts/install-tools`** is the one way to
install one, locally and in CI.  No workflow names a tool version.  The manifest's and the
script's comments describe the format, the sections and the options.

- **The format is a strict subset of TOML**, so a shell script reads it without a parser.  Any
  line outside it, a trailing comment included, is an error, because a half-understood manifest
  would install something else.
- **Entries are keyed by crate, not command.**
- **A tool that must match a library exactly takes the library's version**: `locked:CRATE` is the
  one version `Cargo.lock` has for `CRATE`, and `scripts/install-tools --list` prints that
  version.  `gungraun-runner` is one, because gungraun refuses a runner of any other version.  A
  copy of the version in `tools.toml` could only disagree with the library, and Dependabot, which
  updates `Cargo.lock` but never reads `tools.toml`, would fail CI on every update of the library.
- **Not in the manifest:** test libraries, which are `=`-pinned dependencies; operating-system
  packages such as Valgrind; and a nightly that can be scoped by directory, which that
  directory's `rust-toolchain.toml` pins.  `[toolchain]` is for one that cannot, such as
  coverage's.
- Run from the repository, the script builds with the pinned toolchain.

## In CI

- **A job installs only what it uses**, with `./.github/actions/install-tools`.
- The cache of installed tools is keyed on the versions `--list` prints, so a library update
  that moves a `locked:` tool misses the cache and builds it.
- The **Verification tools install** job installs every `[cargo-install]` entry and checks each
  version, so a bad pin fails on the pull request that introduces it.
- **Packages from apt go through the organisation's shared `apt-install` action**, in
  `L337-org/github-workflows`, so every repository installs from apt the same way; that
  repository's README says what it does and why.

## What the tests enforce

`tool_manifest`, in the ordinary run:

- the manifest is well formed, and the script reads it exactly as the test does;
- no workflow or local action installs a tool another way, names a toolchain or a manifest tool's
  version, or installs from apt except through `apt-install`;
- the script reads a `locked:` version from `Cargo.lock` as the test does, and stops when
  `Cargo.lock` has no version of the crate or more than one;
- `gungraun-runner` is `locked:gungraun`, because gungraun refuses a mismatched runner;
- the script runs under macOS's bash 3.2, the oldest it supports.

**These tests are Unix-only.**  When Windows joins the test matrix, how tools install there needs
deciding, rather than these tests being compiled out, which would pass having checked nothing.

## Checklist: adding or changing a tool

1. Add the crate and its exact version under `[cargo-install]`, or change it there.  Nothing else
   names it.
2. If it must match a library's version exactly, as `gungraun-runner` matches `gungraun`, give it
   `locked:CRATE` instead, naming the library; updating the library then updates the tool.
3. If it needs a nightly that cannot be scoped by directory, add `nightly-<purpose>` under
   `[toolchain]` and its components under `[toolchain-components]`.
4. In the job that uses it, install it with `./.github/actions/install-tools`, naming only what
   that job uses.
5. Run `cargo test --locked --test tool_manifest`.
6. A new CI job must be a required status check: see `workspace.md`.
