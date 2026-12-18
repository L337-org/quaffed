# quaffed

**quaffed**, the QUAntiFied File EDitor, is an editing language for making mechanical changes to
code quick, accurate and reliable.  Edits are structural rather than textual, and they are
*quantified*: every edit declares how many matches it expects and what must be true before and
after it, and if anything differs the edit does not happen at all.  You find out at the end.

The binary is `quaff`, so you quaff a file, or quaff every file in a repository.

## Status

**Pre-release.**  Until 1.0 every release is a pre-release, and its version says how far along
it is.  Each stage runs from its version until the next stage's:

| Version | Stage | Meaning |
|---|---|---|
| 0.1.x | MVP | A proof of concept, to show whether the project has value. |
| 0.5.x | Alpha | A usable subset of the features. |
| 0.9.x | Beta | Fully featured, but still work in progress. |
| 1.0.0 | Release | The first release meant to be safe in production. |

## Installing

On Debian or Ubuntu, amd64 or arm64, from the L337-org APT repository.  It has a main
repository for full releases and a testing repository for pre-releases, which is where every
release before 1.0 is.  Add both:

```bash
curl -fsSL https://apt.l337.org/l337-apt.gpg | sudo tee /usr/share/keyrings/l337-apt.gpg >/dev/null
echo "deb [signed-by=/usr/share/keyrings/l337-apt.gpg] https://apt.l337.org/ ./" | sudo tee /etc/apt/sources.list.d/l337-apt.list
echo "deb [signed-by=/usr/share/keyrings/l337-apt.gpg] https://apt.l337.org/testing/ ./" | sudo tee /etc/apt/sources.list.d/l337-apt-testing.list
sudo apt update
sudo apt install quaffed
```

`sudo apt upgrade` then takes the newest release in either: pre-releases from the testing
repository, full releases from the main one.  Removing the testing line once you are on
1.0 or later stops further pre-releases.

Packages are also attached to each [GitHub release](https://github.com/L337-org/quaffed/releases).

On macOS, Intel or Apple silicon, releases from 0.1.2 install with [Homebrew](https://brew.sh)
from the organisation's tap.  Every 0.x release is a pre-release, so until 1.0 there is only the
testing formula:

```bash
brew install l337-org/tap/quaffed-testing
```

Releases from 0.1.2 also have an archive attached, `quaffed-<version>-macos-universal.tar.gz`,
holding `quaff` and its licences.  To install without Homebrew, fetch it with `curl` and put
`quaff` somewhere on your `PATH`:

```bash
version=X.Y.Z   # the release you want
curl -fsSL "https://github.com/L337-org/quaffed/releases/download/v$version/quaffed-$version-macos-universal.tar.gz" | tar -xz
sudo install -d /usr/local/bin
sudo install "quaffed-$version-macos-universal/quaff" /usr/local/bin/quaff
```

It is not notarised by Apple, so macOS may refuse to open a copy downloaded with a browser.

## Building from source

With a Rust toolchain installed (the version is pinned in `rust-toolchain.toml`, which rustup
picks up automatically):

```bash
git clone https://github.com/L337-org/quaffed.git
cd quaffed
cargo build --release
./target/release/quaff -h
```

## Running

```bash
quaff TODO                 # every TODO in the project, from wherever you are in it
quaff TODO src             # only under src
quaff -s TODO -s FIXME     # two searches, in turn
quaff -p 'open($args...)'  # every call of open in the project's code, whatever its layout
quaff -e 'find "TODO" expect none' src   # fail, exit 2, if any TODO is left
quaff -f checks.quaff      # a script file; -f - reads one from standard input
quaff -h                   # the rest
```

Each match prints as `path:line:column-endline:endcolumn: text`.  With no assertion, the exit
status is 0 when something was found and 1 when nothing was.  With assertions, it is 0 when
every one held and 2 when one did not.  `quaff -h` lists the rest, and
[docs/language.md](docs/language.md) is the full reference, with examples and edge cases.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for setup, conventions and how to submit a change, and
[CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) for the standards expected of everyone taking part.
Security issues are reported privately; see [SECURITY.md](SECURITY.md).

## Privacy

quaffed makes no network connections and collects nothing; see [PRIVACY.md](PRIVACY.md).

## Licence

GPL-3.0-or-later; see [LICENSE](LICENSE).  Running `quaff` over a project's files does not make
that project a derivative work, in the same way that compiling with a GPL compiler does not, and
scripts you write for it carry whatever licence your own project chooses.
