// SPDX-License-Identifier: GPL-3.0-or-later
// SPDX-FileCopyrightText: 2026 Gavin Lucas

//! The help, printed by `-h` and `--help`, and the version, printed by `--version`.
//!
//! The help is written for a reader who has never seen `quaff`, an agent above all, and must be
//! enough on its own to drive it: every invocation form and every statement has a worked example
//! under _Examples_.  `tests/help_examples.rs` builds the project the examples show and runs every
//! `$ quaff` line in a fresh copy of it, so an example that stops working fails the build.  The
//! help's examples section of `architecture/testing.md` says how that test reads the help.
//!
//! Nothing here names a language structural patterns apply to: those are listed once, from
//! [`LANGUAGES`], and the rest is written for every one of them.

use crate::languages::LANGUAGES;

/// The help, for `-h` and `--help`, and on standard error when no arguments are given.
pub fn help() -> String {
    format!(
        "quaff {} - the QUAntiFied File EDitor\n{}",
        env!("CARGO_PKG_VERSION"),
        BODY.replace("{languages}", &languages())
    )
}

/// The languages structural patterns apply to, each with its files' extensions, from the list
/// that decides a file's language, so that the help cannot fall behind it.
fn languages() -> String {
    LANGUAGES
        .iter()
        .map(|language| {
            let extensions: Vec<String> = language
                .extensions()
                .iter()
                .map(|e| format!(".{e}"))
                .collect();
            format!("{} ({})", language.language(), extensions.join(", "))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// What `--version` prints: the version from the workspace manifest.
pub fn version() -> String {
    format!("quaff {}\n", env!("CARGO_PKG_VERSION"))
}

/// The help after its first line.  Raw, so that the examples read as they are typed.
const BODY: &str = r#"
quaff searches and edits the files of a project, by text or by the structure of the code.  Text
is matched as written, in any file.  A structural pattern is code with holes in it, matched by
its syntax rather than its text, so whatever its layout, comments or redundant parentheses.
Every edit says how many matches it expects, and the run writes all of its edits or none.

Structural patterns apply to {languages}.

Usage:
  quaff TEXT [PATH]        search the project for TEXT
  quaff -s TEXT [PATH]     the same, with TEXT given as an option
  quaff -p PATTERN [PATH]  search the project's code for code shaped like PATTERN
  quaff -e SCRIPT [PATH]   run the statements in SCRIPT
  quaff -f FILE [PATH]     run the script in FILE; -f - reads it from standard input
  quaff --dry-run ...      print each match an edit would change, but write nothing
  quaff -o text ...        print matches as text, the only output this build has
  quaff -j N ...           search at most N files at once
  quaff -h, --help         this help
  quaff --version          the version

-s, -p, -e and -f may each be repeated and mixed, and run in the order given, as one program.
With any of them, the first positional argument is PATH.  TEXT is literal: nothing in it is
special.  Put -- before TEXT that starts with a dash.  The long forms are --string, --pattern,
--expression, --file, --output and --jobs, each taking its value as the next argument or
after =.  Files are searched several at once only when there is enough to search to repay
it, up to as many as the machine runs, or at most N with -j N, N at least 1; what is printed
is the same whatever N.

A script is statements separated by newlines or ;, with # comments.  The statements are:

  find "TEXT"                                     find text; `find` may be left out
  find `PATTERN`                                  find code by its structure, as -p does
  replace string "TEXT" with "TEXT" expect COUNT  replace text
  replace `PATTERN` with `CODE` expect COUNT      replace code, keeping what $names matched
  delete `PATTERN` expect COUNT                   delete code, with its line if it is alone

and each takes, in this order, `in`, `where` and `expect`, each at most once:

  in "PATH"            look only at this path, or glob: wildcards go outside the quotes, as
                       in "src/"**".py"; a glob matches the whole path
  where TEST           keep a match only if TEST holds: FILE or a $name, then `matches` or
                       `contains`, then quoted text, a glob or a `PATTERN`; join tests with
                       `and`, and turn one round with `not`.  There is no `or`.  FILE is the
                       path as printed, so FILE contains "x" is x anywhere in the path, not in
                       the file
  expect COUNT         an assertion: fail, exit 2, unless the number of matches is COUNT.
                       COUNT is N, at least N, at most N, N or none, none or any

A replace or a delete must say how many it changes, and changes nothing unless the count
holds.  Consecutive assertions are one block: every one is checked, each that fails is
reported, and the run stops after the block.  Every edit is written at the end of the run, into
each file in place, or none is - unless quaff is killed while writing, which can leave a file
half-written.

Text is double-quoted and a pattern backticked, and nothing inside either is escaped: to include
the delimiter, fence the operand with three or more, as """ say "hi" """ for say "hi": a fence
trims one space from each end.  Adjacent operands join, $^ between them is a line break, and
^ and $ outside the quotes anchor to the start and end of a line.

A search covers this directory.  PATH narrows it to one file or directory, relative to this
directory, or from the project root - the nearest directory at or above this one that holds
.git - when it begins :/; a path outside the project is searched by that project's rules.
Files ignored by .gitignore, .ignore or .git/info/exclude are skipped, and so is
version-control metadata.  Hidden files are searched.

A pattern is code in which $name matches any one node - an expression, a statement, an
argument, a parameter, a name - and $name... one or more items in a row; $_ and $... are the
same bound to no name.  A name is ASCII letters, digits and _.  These always match something;
with ~ after the $, a hole may match nothing too, saying so in its spelling: $~name... and
$~... zero or more items, $~name and $~_ zero or one node, each taking something where it can
and the separator beside it where it takes nothing.  A name used twice must match the same
code each time.  Comments, layout and redundant parentheses take no part.  An item whose
place means nothing, such as a keyword argument with its name written, is found by its name
wherever it stands, and the pattern's other items match the rest in order.  A pattern
applies only to files in a language listed above, and one of those in scope that quaff cannot
parse refuses the run.  An edit that would leave such a file unparseable is refused, and
nothing is written.

Each match prints on its own line as path:line:column-endline:endcolumn: text, with columns
counted in characters.  Notes go to standard error, prefixed quaff:.  Binary files are not
searched, and the run says how many there were.

Examples.  Each runs from the root of this project, a git repository, and exits 0; an example
that edits is shown as if run on its own:

  app.py
  | import logging
  |
  |
  | def greet(name):
  |     print("hello", name)  # TODO: log instead
  |
  |
  | def main():
  |     greet("world")
  |     print("done")

  tests/test_app.py
  | from app import greet
  |
  |
  | def test_greet():
  |     greet("you")  # TODO: check the output

  checks.quaff
  | # A lint: run in CI with --dry-run, so that it never writes
  | find `breakpoint()` expect none

Searching text, in any file, comments and strings included:

  $ quaff TODO
      every TODO in the project: app.py:5:29-5:32: TODO, then the one in the test
  $ quaff TODO tests
      only those under tests/
  $ quaff -- --dry-run
      text that starts with a dash, after --: the line in checks.quaff
  $ quaff 'greet('
      the text wherever it is written: both calls, and inside def greet( and def test_greet(

Searching code, by its structure:

  $ quaff -p 'greet($who)'
      only the two calls of greet, whatever they pass it: no definition is a call
  $ quaff -p 'print($a, $b)' :/app.py
      every call of print with two arguments, in app.py from the project root
  $ quaff -o text -p 'print($args...)'
      both calls of print, whatever their arguments
  $ quaff -p 'def $f($~params...): $...'
      every definition, with parameters or none: greet, main and test_greet
  $ quaff -s TODO -p 'greet($who)' tests
      a textual and a structural search in one run, under tests/: the TODO and greet("you")
  $ quaff -j 1 TODO
      one file at a time: the same TODOs, in the same order, as with any other number

Asserting, in a script:

  $ quaff -e 'find "TODO" expect 2'
      holds, so exits 0 and prints both; with expect 3 it fails, exit 2, saying so
  $ quaff -e 'find ^"def" expect 3; find `$x.$y` expect none; find "FIXME" expect at most 1'
      one block of three assertions, all checked: three lines start def, no code reads an
      attribute, and there is at most one FIXME
  $ quaff -e 'find "def greet(name):" $^ "    print" expect 1 or none'
      text across a line break, matching none or one
  $ quaff -e 'find """ "hello" """ expect any'
      text holding its own quotes, fenced
  $ quaff -e 'find "TODO" in "tests/"** expect at least 1'
      scoped by a glob
  $ quaff -e 'find `greet($who)` where not FILE matches "tests/"** expect 1'
      every call of greet outside the tests: greet("world")
  $ quaff -e 'find `print($x, $y)` where $y matches "name" and FILE contains "app" expect 1'
      a test of what $y matched, and of the path

Editing text:

  $ quaff -e 'replace string "hello" with "hi" expect 1'
      prints the match it replaces, and says on standard error how many it replaced

Editing code, keeping what each hole matched:

  $ quaff -e 'replace `print($a, $b)` with `logging.info("%s %s", $a, $b)` expect 1'
      print("hello", name) becomes logging.info("%s %s", "hello", name), and the comment after
      it stays
  $ quaff -e 'delete `print("done")` expect 1'
      deletes the call, and its line with it
  $ quaff --dry-run -e 'delete `print($x)` expect 1'
      prints what it would delete, and writes nothing

Scripts from a file or standard input:

  $ quaff -f checks.quaff
      runs the lint, which holds
  $ echo 'find "TODO" expect 2' | quaff -f -
      the script from standard input

The version:

  $ quaff --version
      quaff and its version

Exit status:

  0  found, or every assertion held
  1  nothing found, with no assertions
  2  an assertion failed
  3  usage or script error
  5  a statement or construct this build does not have
  6  a file to be edited changed after it was read, so nothing was written
  7  I/O error
  9  a file a structural search needs cannot be parsed, or an edit would break a file that
     parses or cannot be written in the file's encoding
"#;
