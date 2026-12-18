# The packages and releasing

A release ships a `.deb` for `amd64` and `arm64` and one archive for macOS, attached to a GitHub
release.  The organisation's APT aggregator, `L337-org/apt`, publishes the `.deb`s from there,
keeping a release marked pre-release out of its main repository; its README says where each goes
and when.  The Homebrew tap, `L337-org/homebrew-tap`, publishes the macOS archive the same way;
its README says which formula each release goes into.  Nothing here pushes to either.  Once the
packages are attached, the release workflow starts both through the shared attach action's
dispatch inputs, with the organisation's publishing App's secrets; that action's README says what
token it uses.  `crates/quaffed/tests/release_workflow.rs` holds the inputs.

## What is in the Linux package

`quaffed_<version>_<arch>.deb` installs `/usr/bin/quaff`, a copyright file and a changelog, and
nothing else.  There is no man page.

- **The binary is static musl with mimalloc as its global allocator.**  A glibc build does not run
  on older distributions such as Debian 11 or Ubuntu 20.04; a static musl build does.  musl's own
  allocator makes parsing markedly slower, so mimalloc replaces it, at the cost of a higher peak
  memory.  Other builds keep the platform allocator.
- **It is built with the `dist` profile** in the root `Cargo.toml`, whose comment says why it is
  not `release`.  The `profiling` and `benchmarks` profiles inherit it (`performance.md`).
- **Building it needs a musl C compiler**, `musl-tools`, for mimalloc and for Ruff's parser
  through `stacker` and `psm`.  Without it the build fails with *"failed to find tool
  "x86_64-linux-musl-gcc""*.
- **The version** is the workspace's (`workspace.md`), read by `scripts/workspace-version`, and
  the release's tag must be `v` followed by it.

### The copyright file

`packaging/deb/copyright` is hand-written in Debian's machine-readable format and accounts for
everything the binary contains, in the Linux package and the macOS archive alike; its own `Comment`
says how paragraphs are named and why libunwind has none.  `crates/quaffed/tests/packaging.rs`
fails naming any linked crate without a paragraph, and checks the codec tables' paragraph
(`encoding.md`) names the CPython release they were generated from.  The toolchain's parts are
outside what the test reads, so are kept by hand: check musl's paragraph when the toolchain's musl
target changes.

When the test names a crate:

1. Read the crate's licence files and its `Cargo.toml` for its holders and its licence.
2. If an existing paragraph has exactly those holders and that licence, add `crates.io/NAME/*` to
   its `Files`; otherwise add a paragraph for it.
3. If its licence is not yet carried, add a `License` paragraph with the text, or the
   `/usr/share/common-licenses` path where Debian ships it.  A Mac has no such directory, so for a
   path, the macOS archive carries the text instead:
   1. add it as `packaging/mac/<file>`, as `packaging/mac/LICENSE-APACHE` is;
   2. end the paragraph with "In the macOS archive it is the file <file>.";
   3. copy it into the archive in `scripts/build-mac`, and add it to the `files` it packs;
   4. add it to the files `scripts/test-mac` expects the archive to hold.

   `crates/quaffed/tests/packaging.rs` fails, naming the step, until each is done.
4. When a crate offers a choice, use one the file already carries, and say what was offered in the
   paragraph's `Comment`.

## The macOS archive

`quaffed-<version>-macos-universal.tar.gz` holds one directory of the same name, and in it
`quaff`, the copyright file, and the texts of the two licences that file only points to.

- **One binary for Intel and Apple silicon**, so that whatever fetches it has one URL and one
  checksum.  One archive for each was the alternative: half the download, and two of everything
  for a Homebrew formula to keep in step.
- **An archive, not an installer or an application bundle.**  It is what a Homebrew formula
  installs from: one top-level directory, which Homebrew enters, and nothing to build.  The
  binary links only the system's libraries, so Homebrew has nothing in it to rewrite.
- **The signature is ad hoc**: it satisfies the kernel, which refuses an unsigned arm64 binary,
  and names no developer.  Homebrew and `curl` do not mark what they download as quarantined, so
  macOS does not ask for more.  **Accepted limitation:** a browser does mark it, and macOS can
  then refuse to open it.  Signing as a known developer and notarising needs a paid Apple
  account and its credentials in the release.
- **It keeps macOS's own allocator**; mimalloc is there for musl.
- **The file's name does not say whether a release is a pre-release**, as the `.deb`'s does not.
  The GitHub release's own flag does, and whatever publishes the archive reads it there.

## Building the Linux package

```bash
sudo apt-get install musl-tools lintian
scripts/build-deb amd64     # on an amd64 Linux machine
scripts/build-deb arm64     # on an arm64 Linux machine
scripts/build-deb --dev amd64              # a development build, for testing
scripts/test-deb target/deb/quaffed_*.deb  # install it on each target distribution and run it
```

`scripts/build-deb`'s header and comments say how it builds: the `--dev` version, building each
architecture natively, timestamps from the commit, xz compression, and the lintian findings it
accepts.

- **CI builds without `--dev`**, so every pull request runs exactly the packaging a release runs.
- **lintian is a gate**: any finding beyond the missing man page and the static-binary finding
  fails the build.  Both are accepted because the package is for trying quaff out, not held to
  Debian policy.
- **Only Rust is pinned**: the C compiler that builds mimalloc comes from the runner image, so a
  re-run after an image update can build different bytes.

**Accepted limitation:** the attach step replaces a package already on the release when the build
differs, with a warning, so **Re-run all jobs** on a release that already finished can change a
published package.  Not refused, because a tag has one release, so a re-run of its run or
publishing it again is the only way there, and refusing would need its own check for a run that
already succeeded; the checklist's step 4 says to re-run only the failed jobs, which attach the
packages already built.

## Building the macOS archive

```bash
scripts/build-mac --dev universal             # a development build, on a Mac
scripts/test-mac target/mac/quaffed-*.tar.gz  # unpack it and run it
```

`scripts/build-mac`'s header and comments say how it builds.  It needs Xcode's command line tools.

- **Both architectures are built on one Mac**, since Apple's toolchain compiles for either and no
  second one is needed.  Rust needs its standard library for each, which rustup installs.  With a
  Rust that has only its own Mac's, build that architecture alone, as
  `scripts/build-mac --dev arm64` or `x86_64`.
- **If rustup comes from Homebrew, put its bin directory first on `PATH`** for a universal build:
  `PATH="$(brew --prefix rustup)/bin:$PATH" scripts/build-mac --dev universal`.  The script says
  so when the Rust it finds cannot build an architecture.

## CI

`.github/workflows/package.yaml` builds every package on every pull request and runs each one's
test; its header says how.  Its jobs are meant to be required status checks
(`workspace.md`), and `release.yaml` calls it, so a package is installed and run before it can
ship.

## The package install test

`scripts/test-deb PACKAGE` checks that a built package installs and runs, on every pull request and
before every release, in the *Debian package* job.  Its header, and that of
`packaging/deb/install-test/check`, which runs in each container, say how.  The check installs
the package and checks its version, then hands over to `packaging/check-quaff`.  A failure names
the step.

**`packaging/check-quaff` is what every package's test asks of the `quaff` it installed**: that it
is the one on `PATH`, prints its help and its version, refuses a debug-only option as unknown (the
pausing section of `testing.md`), and answers searches whose results are known, so a binary that
runs but answers wrongly fails.  It also makes an edit, then refuses one whose assertion fails
without changing the file, which runs each platform's own way of writing.  A check that holds for
any package belongs there.

**The target distributions are the Dockerfiles in `packaging/deb/install-test/`**, each a single
`FROM` pinned by digest; Dependabot refreshes the digest and never proposes another release.  For
each of Debian and Ubuntu there are two:

- **A floor**: a release old enough that a glibc build would not run there, since the static musl
  binary exists to run on one.  It is a chosen release, and may be past its own support, since
  the test needs no package archive.
- **A current release**: what a new user is most likely to have, re-chosen by hand, below.

**The guard has a negative test on every run**: `scripts/break-deb` builds two broken copies, and
the job fails unless `test-deb` fails each at the expected step.

Locally, `test-deb` needs docker on a host of the package's architecture;
`scripts/test-deb PACKAGE debian-13` tests one distribution.  `break-deb` needs `dpkg-deb`.

### Checklist: changing the target distributions

1. Add, remove or rename a Dockerfile in `packaging/deb/install-test/`, named for the
   distribution and release, with a single `FROM <image>:<tag>@sha256:<digest>`.  The digest is
   the multi-architecture index's, from `docker buildx imagetools inspect`, which must list both
   `linux/amd64` and `linux/arm64`.
2. Run `scripts/test-deb` against it locally; CI runs every Dockerfile on both architectures.
3. When Debian publishes a new stable release or Ubuntu a new long-term release, re-choose the
   current release this way.

## The macOS archive's test

`scripts/test-mac ARCHIVE` checks that a built archive unpacks and runs; its header says what it
checks before handing over to `packaging/check-quaff`.  It can run only the half of the binary that
is for the Mac it is on, so CI runs it on an Apple silicon Mac, in the job that builds the archive,
and again on an Intel one; each job's comment names its runner and says why.

**It has a negative test on every run**: in the build job, `scripts/break-mac` builds two broken
copies, and the job fails unless `test-mac` fails each at the expected step.

macOS runners are scarce, so CI asks for as few as it can, and a pull request's newer push cancels
the package workflow's run for the older one.

It does not install with Homebrew: the formula and its install test are the tap's,
`L337-org/homebrew-tap`.

## Releasing

`.github/workflows/release.yaml` runs when a release is **published**; pushing a tag ships
nothing.  Its header and steps say what it checks and attaches; the shared steps are the
organisation's release actions from `L337-org/github-workflows`, whose README says what each
does.

### Checklist

1. The workspace version is already the release's, bumped when its work started.  Merge to `main`.
2. Draft a release on GitHub with tag `v<version>` on `main`'s commit, **mark it as a pre-release**,
   and write the notes by hand on top of the generated ones.  Preflight refuses a 0.x release
   that is not marked, and the mark is what keeps its packages out of the APT main repository,
   which every user has.  The tag carries no stage suffix: the version shows the stage, as
   the README's _Status_ says.
3. Publish it, then watch the Release workflow to the end: the first run after a change to it is
   the test of that change.  Its attach step ends by starting the APT aggregator and the Homebrew
   tap's publish workflow, and says so in its log for each.
4. If a job failed, read why and use **Re-run failed jobs**, which attaches the packages already
   built, and starts both again if either was what failed; **Re-run all jobs** builds them
   again, and after a runner-image update can build different bytes.  Preflight reads the
   pre-release flag from the release itself.  If the cause is a defect in what was built, fix it
   and release a new version.

A failed or cancelled release run is posted to Slack (`workspace.md`), so one whose job outlasted
its timeout is heard about too.  A release whose only unfinished jobs got no hosted runner is
started again first.
