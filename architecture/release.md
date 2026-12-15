# The Linux package and releasing

A release ships a `.deb` for `amd64` and `arm64`, attached to a GitHub release.  The
organisation's APT aggregator, `L337-org/apt`, publishes them from there, keeping a release
marked pre-release out of its main repository; its README says where each goes and when.
Nothing here pushes to it.  Once the packages are attached, the release workflow starts the
aggregator through the shared attach action's dispatch inputs, with the `APT_PUBLISH_APP_ID` and
`APT_PUBLISH_PRIVATE_KEY` secrets; the action mints a token for `L337-org/apt` alone with
`actions: write` alone, which can start its workflow but not push.
`crates/quaffed/tests/release_workflow.rs` holds the inputs.

## What is in the package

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
everything the binary contains; its own `Comment` says how paragraphs are named and why
libunwind has none.  `crates/quaffed/tests/packaging.rs` fails naming any linked crate without a
paragraph, and checks the codec tables' paragraph (`encoding.md`) names the CPython release they
were generated from.  The toolchain's parts are outside what the test reads, so are kept by hand:
check musl's paragraph when the toolchain's musl target changes.

When the test names a crate:

1. Read the crate's licence files and its `Cargo.toml` for its holders and its licence.
2. If an existing paragraph has exactly those holders and that licence, add `crates.io/NAME/*` to
   its `Files`; otherwise add a paragraph for it.
3. If its licence is not yet carried, add a `License` paragraph with the text, or the
   `/usr/share/common-licenses` path where Debian ships it.
4. When a crate offers a choice, use one the file already carries, and say what was offered in the
   paragraph's `Comment`.

## Building it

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

## CI

`.github/workflows/package.yaml` builds both packages on every pull request and runs the package
install test on each; its header says how.  Its jobs are meant to be required status checks
(`workspace.md`), and `release.yaml` calls it, so a package is installed and run before it can
ship.

## The package install test

`scripts/test-deb PACKAGE` checks that a built package installs and runs, on every pull request and
before every release, in the *Debian package* job.  Its header, and that of
`packaging/deb/install-test/check`, which runs in each container, say how.  The check installs
the package, checks its version and path, runs `quaff --help`, checks a debug-only option is
refused as unknown (the pausing section of `testing.md`), and runs searches whose results are
known, so a binary that runs but answers wrongly fails.  A failure names the step.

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
   the test of that change.  Its attach step ends by starting the APT aggregator and logs the
   aggregator run's link.
4. If a job failed, read why and use **Re-run failed jobs**, which attaches the packages already
   built, and starts the aggregator again if that was what failed; **Re-run all jobs** builds them again, and after a runner-image update can build
   different bytes.  Preflight reads the pre-release flag from the release itself.  If
   the cause is a defect in what was built, fix it and release a new version.

A failed release run is posted to Slack (`workspace.md`).
