# The quaff language

A reference to what `quaff` does, as built: the command line, scripts, textual and structural
search, what is searched, what is printed, and the edge cases, with examples.  `quaff -h` is the
short summary.  Structural search and editing apply to the languages listed under [Which
files](#which-files), and the examples are written in one of them.

The examples run against this small project, a git repository with `src/` and `docs/`:

```
src/app.py
src/totals.py
docs/notes.md
```

```python
# src/app.py
import logging

log = logging.getLogger(__name__)


def handle_request(request, response):
    # TODO: check the session
    user = load_user(request)
    if user is None:
        return response.error(404)
    log.info("user %s", user.name)
    return response.ok(render(user, response))


def load_user(request):
    return lookup(request.args["id"],
                  default=None,)
```

```python
# src/totals.py
def total(items):
    subtotal = sum(item.price for item in items)
    tax = subtotal * 0.2
    return subtotal + tax


def discount(price, rate):
    return price - price * rate
```

```markdown
# docs/notes.md
# Notes

TODO: write the deployment guide.
handle_request(request, response) is the entry point.
```

Some examples use a `play/` directory beside them, with these two files:

```python
# play/nested.py
wrap(wrap(1))
same(a + b, a+b)
same(a, b)
x = ( (a + b) ) * c
y = a + b * c
s = "ab" "c"
t = 'abc'
u = f"{a}" f"{b}"
open_db()
a = 1
close_db()
```

```python
# play/more.py
call(  # the first argument
    first,
    second,
)
greet("$name")
for i in range(3):
    pass
else:
    done()
```

In each example, what `quaff` prints to standard output and standard error is shown together,
with the exit status after it.  Structural examples over the whole project also print, for
`docs/notes.md`, the note
`1 text-tier file not searched for structural patterns, which apply only to files with structural support`;
after the first, it is left out, and so is the exit status where it is 0.  A file's block starts
with its path as a `#` line, which is not part of the file, so its first line is the one after
that.

## Contents

- [Running quaff](#running-quaff)
- [Textual search](#textual-search)
- [Scripts](#scripts)
- [Paths and globs](#paths-and-globs)
- [Assertions](#assertions)
- [Replacing text](#replacing-text)
- [Structural search](#structural-search)
- [Replacing code](#replacing-code)
- [Deleting code](#deleting-code)
- [What is searched](#what-is-searched)
- [Encodings](#encodings)
- [Output](#output)
- [Exit codes](#exit-codes)
- [Peculiarities](#peculiarities)

## Running quaff

```
quaff TEXT [PATH]          search the project for TEXT
quaff -s TEXT [PATH]       the same, with TEXT given as an option
quaff -p PATTERN [PATH]    search the project's code for code shaped like PATTERN
quaff -e SCRIPT [PATH]     run the statements in SCRIPT
quaff -f FILE [PATH]       run the script in FILE; -f - reads it from standard input
quaff --dry-run ...        print each match an edit would change, but write nothing
quaff -o text ...          print matches as text, the only output this build has
quaff -j N ...             search at most N files at once
quaff -h, --help           the help
quaff --version            the version
```

Long forms: `--string`, `--pattern`, `--expression`, `--file`, `--output` and `--jobs`, each
taking its value as the next argument or after `=`.  A short option never takes `=`: `-s=x` is an
unknown option.

- **`-s`, `-p`, `-e` and `-f` can be repeated and mixed**, and run in the order given, as one
  program.
- **With any of them, the first positional argument is the scope**, `PATH`.  Without them, it is
  the text to search for.
- **There is one scope at most.**  More is refused, because the shell has usually expanded a glob:

  ```
  $ quaff a b c
  quaff: 2 scope arguments, "b", "c"; quaff takes one.  The shell has probably expanded a glob: name one file or directory instead
  [exit 3]
  ```

- **`--` ends the options**, so text starting with a dash can be searched for: `quaff -- -v`.
- **`quaff` with no arguments** prints the help to standard error and exits 3.
- **The help teaches by example**: every form and statement has one, run from the root of a
  small project it shows.  `--help` and `--version` end the reading of the options: nothing
  after them is read, but the options before them must be well formed, so `quaff TODO --help`
  prints the help and `quaff --frob --help` is an unknown option.
- **`-o text` is the output described under [Output](#output)**, and the default.  Any other
  output is one this build does not have, exit 5:

  ```
  $ quaff -o json TODO
  quaff: the output "json" is not in this build, which has only -o text
  [exit 5]
  ```

- **Files are searched several at once when there is enough to search to repay it**: up to as
  many as the machine runs at once, or at most `N` with `-j N`, which takes a whole number, 1 or
  more.  How many, under that limit, follows from the files' sizes, and from whether a structural
  pattern parses them, which costs more than searching text: a few small files are searched one
  at a time, since starting a thread would cost more than it saves, and a large tree uses the
  whole limit.  A file is always searched on one thread, so one file is searched alone however
  large it is.  `-j 1` searches one file at a time.  What is printed, and the exit code, are the
  same whatever the number, and the same on every run: each file's matches are taken in the
  order the files are found.  Where the work is worth more than one at once but quaff cannot
  tell how many the machine runs, or the system will not start as many threads as meant, it
  searches fewer at once and says so in a note:

  ```
  quaff: searched 2 files at a time rather than 8, as the system would start no more threads: Resource temporarily unavailable (os error 11); -j sets how many
  ```

  ```
  $ quaff -j 0 TODO
  quaff: -j "0" is not a number of files to search at once: give a whole number, 1 or more
  [exit 3]
  ```

### The project, and the scope

- **The project** is the nearest directory at or above the current one that holds `.git`.  With
  no project, the current directory stands in for it.
- **A search covers the current directory by default**, and `:/` names the whole project.
- **`PATH` narrows it** to one file or directory, by the [path rules](#paths-and-globs) `in` and
  `FILE` follow: relative to the current directory, or from the project root after `:/`.  It must
  exist (exit 7 otherwise).  It is a plain path, never a glob: a quoted glob is reported as not
  found, and one holding a double quote is refused (exit 3), pointing to `in`, which takes globs.
- **A path outside the project is searched**, since you named it, by that project's own ignore
  files and declarations; with no project there, the directory named stands in for one, as it
  would if quaff were run from inside it.
- **Paths in the output are relative to the current directory**, so from `src/`:

  <!-- check: cwd src -->
  ```
  $ quaff TODO
  app.py:7:7-7:10: TODO
  [exit 0]

  $ quaff TODO :/
  ../docs/notes.md:3:1-3:4: TODO
  app.py:7:7-7:10: TODO
  [exit 0]
  ```

## Textual search

```
$ quaff TODO
docs/notes.md:3:1-3:4: TODO
src/app.py:7:7-7:10: TODO
[exit 0]

$ quaff TODO src
src/app.py:7:7-7:10: TODO
[exit 0]

$ quaff -s TODO -s FIXME
docs/notes.md:3:1-3:4: TODO
src/app.py:7:7-7:10: TODO
quaff: no matches for "FIXME"
[exit 0]
```

- **The text is literal.**  Nothing in it is special: `^`, `$`, `*`, `[` and `\` match
  themselves.
- **Matches do not overlap**, and are found left to right: `aa` occurs once in `aaa`.
- **With no assertion, the exit status says whether anything was found**: 0 if any query found
  something, 1 if none did.  A query that finds nothing is noted on standard error.

## Scripts

A script is statements separated by newlines or `;`, with `#` comments.  It comes from `-e`, from
a file with `-f`, or from standard input with `-f -`.

```text
# checks.quaff
find "TODO" expect 1
find `return $x` expect at least 1 # every function returns
```

<!-- check: with checks.quaff -->
```
$ quaff -f checks.quaff src
src/app.py:7:7-7:10: TODO
src/app.py:10:9-10:34: return response.error(404)
src/app.py:12:5-12:46: return response.ok(render(user, response))
src/app.py:16:5-17:32: return lookup(request.args["id"], default=None,)
src/totals.py:4:5-4:25: return subtotal + tax
src/totals.py:8:5-8:31: return price - price * rate
```

A script in the project is a file like any other, so over the whole project `checks.quaff` would
also find the `TODO` in its own first line; the scope `src` leaves it out.

### Statements

| statement | means |
| --- | --- |
| `find "TEXT"` | a textual search; `find` may be left out, so `"TEXT"` alone is the same |
| ``find `PATTERN` `` | a structural search, the same as `-p PATTERN` |
| `find ... expect COUNT` | an [assertion](#assertions) |
| `replace string "TEXT" with "TEXT" expect COUNT` | a [textual replace](#replacing-text) |
| ``replace `PATTERN` with `CODE` expect COUNT`` | a [structural replace](#replacing-code) |
| ``delete `PATTERN` expect COUNT`` | a [structural delete](#deleting-code) |

A misspelt statement is refused, naming the ones there are:

```
$ quaff -e 'fnd "x"'
quaff: -e expression 1, at character 1: unknown statement: `fnd`; the statements in this build are find, replace and delete
[exit 5]
```

### Operands

**Text is double-quoted, and a structural pattern is backticked.  Nothing inside either is
escaped**: a backslash is always a backslash.

- **To include the delimiter, fence with three or more**: the operand closes at the next run of
  exactly that length.

  ```
  $ quaff -e 'find """ ["id"] """'
  src/app.py:16:31-16:36: ["id"]
  [exit 0]
  ```

- **A fence of three or more trims one space from each end** when the content starts and ends
  with one and is at least two characters long, so `""" "x" """` is `"x"`, while `""" """` is
  a single space.  A single-delimiter operand is never trimmed.
- **`""` is the empty operand**, so a run of two never opens a fence.
- **An operand may span lines.**

### Joining, line breaks and anchors

A textual operand can be built from pieces:

- **Adjacent quoted pieces join** with nothing between them: `"ab" "cd"` is `abcd`.
- **`$^` between two pieces is a line break**, matching LF, CRLF or a lone CR, whichever the
  file has:

  ```
  $ quaff -e 'find "(request):" $^ "    return"'
  src/app.py:15:14-16:10: (request): return
  [exit 0]
  ```

- **`^` before the first piece anchors to the start of a line, and `$` after the last to its
  end:**

  ```
  $ quaff -e 'find ^"def "'
  src/app.py:6:1-6:4: def 
  src/app.py:15:1-15:4: def 
  src/totals.py:1:1-1:4: def 
  src/totals.py:7:1-7:4: def 
  [exit 0]
  ```

  A CRLF is one line ending, so neither anchor holds between its CR and its LF.

- **None of these apply to a backticked pattern**, which is anchored by its shape.

### Scope and filters: `in` and `where`

A statement's clauses follow its operand in the order `in`, `where`, `expect`, each at most once.

- **`in` says which files a statement looks at**: a path or a glob, by the
  [path rules](#paths-and-globs).

  ```
  $ quaff -e 'find "TODO" in "src"'
  src/app.py:7:7-7:10: TODO
  [exit 0]
  ```

- **`where` keeps what passes its tests**: `matches` and `contains`, of `FILE` or of a
  metavariable the pattern binds, joined with `and` and turned round with `not`.  There is no
  `or`: write a statement for each alternative.

  ```
  $ quaff -e 'find "TODO" where not FILE matches **".md"'
  src/app.py:7:7-7:10: TODO
  [exit 0]
  ```

- **A metavariable is compared by what its match bound**: a string literal by its content, as
  written between its quotes, with the quotes and any prefix taking no part, and any other code
  by its text.  A glob over a value takes the same markers as a path's, with a line in place of
  a directory name, so `*` stays within a line and `**` crosses lines:

  ```
  $ quaff -e 'find `log.info($s, $x)` where $s matches "user "*'
  src/app.py:11:5-11:34: log.info("user %s", user.name)

  $ quaff -e 'find `return $x` where not $x contains "("'
  src/totals.py:4:5-4:25: return subtotal + tax
  src/totals.py:8:5-8:31: return price - price * rate
  ```

- **With a backticked pattern, `matches` is the pattern matching the bound node itself, and
  `contains` it matching the node or anything inside it:**

  ```
  $ quaff -e 'find `return $x` where $x matches `response.$m($a)`'
  src/app.py:10:9-10:34: return response.error(404)
  src/app.py:12:5-12:46: return response.ok(render(user, response))

  $ quaff -e 'find `return $x` where $x contains `render($a, $b)`'
  src/app.py:12:5-12:46: return response.ok(render(user, response))
  ```

  A name the `where`'s pattern shares with the statement's is the same code in both, as a name
  used twice in one pattern is: `find `pair($m, $u)` where $m matches `format($u)`` keeps
  `pair(format(a), a)` but not `pair(format(a), b)`.  A shared name must be one node in both,
  never a sequence in either (exit 3).
- **A match is kept if any way it binds its names passes the whole `where`.**  In
  `connect($before..., $x, $after...)`, `$x` can be any argument but the first and last, so
  `where $x contains "password"` keeps a call with a password anywhere among them - and
  `where not $x contains "password"` keeps a call any of whose middle arguments has none, which
  is not the same as having no password at all.
- **A test of a metavariable must test one the pattern binds to one node**: a textual search binds
  none, `$_` binds nothing, and a sequence binds many, so each is refused (exit 3).  A test is
  also one more use of its name: where a pattern and its `where` together would make the search
  grow faster than the square of a list's length, as two names used twice can
  ([Runs of statements](#runs-of-statements)), the statement is refused the same way.
- **A file a statement leaves out by its path is never parsed for it**, so a file there that
  quaff cannot parse cannot [refuse the run](#which-files): leave it out with `in`, or with
  `where not FILE matches`.
- **The scope on the command line narrows every statement and never widens one**: a statement
  with an `in` looks only at what is in both.  A note says so where the scope is deeper than the
  `in`, or shares nothing with it, so that the statement looks at nothing.

## Paths and globs

The scope on the command line, `in` and `FILE` follow one set of rules.

- **A path is relative to the current directory**, as the output prints it, so from `src/` a
  file in `docs/` is `../docs/notes.md`.  **One that begins `:/` starts at the project root**,
  or the current directory with no project: from `src/`, `in ":/docs"` is the root's `docs/`.
  Only a leading `:/` counts, and a directory really named `:` is written `./:`.  **An absolute
  path is where it says**, whatever the current directory: `in "/srv/app/"**".py"` is every
  `.py` file under `/srv/app`.
- **A glob's leading directory is a directory on disk**, as a path with no wildcard is: its
  text up to the last `/` before any wildcard.  So from `src/`, `"../"**` is every file under
  the parent, `src/` included, as `in ".."` is, though the output prints those as `app.py`
  rather than `../src/app.py`.  Through a symbolic link it is where the link leads: where
  `alias` links to `src`, `in "alias/"**` finds the files of `src`, as `in "alias"` does.  A
  glob with no leading directory, such as `**".py"`, is matched against the path as printed.
- **A path with no wildcard names a file or a directory**, and a directory stands for everything
  under it: `in "src"`, `where not FILE matches "src/app.py"`.
- **A glob is quoted text and wildcards, and text inside quotes is always literal.**  Each
  wildcard is a marker outside the quotes, joined to the text beside it, so nothing is ever
  escaped:

  | marker | matches |
  | --- | --- |
  | `*` | any run of characters within one directory name |
  | `**` | any run of characters, across directory names |
  | `?` | one character, never `/` |
  | `[abc]`, `[a-z]`, `[!a]` | one character in the set, or with `!` first one not in it, never `/` |
  | `{"src","tests"}` | any one of the alternatives, each quoted text and wildcards in turn |

  So `in "src/"**".py"` is every `.py` file under `src`, and `where not FILE matches
  **"/test_"*".py"` leaves out test files below the top directory.  In a class, a `]` that is a
  member goes first and a `-` first or last, and nothing else is special.
- **A glob matches the whole path**.  After its leading directory, `..` is an ordinary
  directory name to it.  `FILE contains "x"` is `x` anywhere in the path as printed, the same as
  `FILE matches **"x"**`, so `FILE contains "./"` is those two characters, not a start.
- **An `in` that names nothing there fails the run** (exit 7), as a missing scope does: a path
  that is not there, or a glob whose leading directory is not.  A glob written inside the quotes
  is literal, so `"**/*.md"` names a file of that name, and the message gives the marker
  spelling:

  ```
  $ quaff -e 'find "TODO" in "**/*.md"'
  quaff: -e expression 1, at character 16: `in` names "**/*.md", which is not there; text in quotes is literal, so to match a pattern write **"/"*".md"
  [exit 7]
  ```

- **A `FILE matches` path that names nothing there is only noted**, since it may be there to
  guard against a file that does not exist yet.

## Assertions

A `find` with an `expect` is an assertion: it fails unless the count of matches holds.

```
$ quaff -e 'find "TODO" expect 2'
docs/notes.md:3:1-3:4: TODO
src/app.py:7:7-7:10: TODO
[exit 0]

$ quaff -e 'find "TODO" expect none'
docs/notes.md:3:1-3:4: TODO
src/app.py:7:7-7:10: TODO
quaff: -e expression 1, at character 1: expected no matches of "TODO", found 2
[exit 2]
```

**Counts:** `N`, `at least N`, `at most N`, `N or none`, `none` and `any`.

- **Consecutive assertions are one block.**  Every assertion in it is checked, each that fails
  is reported, and the run stops after the block, exit 2:

  ```
  $ quaff -e 'find "TODO" expect 2; find "FIXME" expect none; find "XXX" expect at least 1'
  docs/notes.md:3:1-3:4: TODO
  src/app.py:7:7-7:10: TODO
  quaff: -e expression 1, at character 49: expected at least 1 match of "XXX", found 0
  [exit 2]
  ```

- **A failure says where the assertion was written**, in the source's terms:
  `checks.quaff:1:1` for a file, `<stdin>:1:1` for standard input, `-e expression 1, at
  character 49` for an inline script.
- **Matches print as they would without the `expect`.**
- **An assertion counts certain matches only.**  Possible matches in a file of unknown encoding
  ([Encodings](#encodings)) are noted, but never counted, so `expect none` can hold while a
  possible match exists.  The note says where, and declaring that file's encoding makes it
  count.
- **An assertion about structure in a scope with nothing it can search fails**, whatever it asks,
  because a count that could not be taken is not a passed one.

## Replacing text

`replace string "TEXT" with "TEXT" expect COUNT` replaces every match of the first text with the
second.  Each match prints as `find` prints it, and a note says what was replaced:

```
$ quaff --dry-run -e 'replace string "response" with "reply" expect 5'
docs/notes.md:4:25-4:32: response
src/app.py:6:29-6:36: response
src/app.py:10:16-10:23: response
src/app.py:12:12-12:19: response
src/app.py:12:37-12:44: response
quaff: dry run: 5 matches in 2 files would be replaced; nothing was written
[exit 0]
```

Without `--dry-run`, the files are written, and the note is `replaced 5 matches in 2 files`.

- **An edit must say how many it changes.**  `expect` is required, with any of the counts an
  [assertion](#assertions) takes; `expect any` opts out.  Zero is never implied: a replace that
  finds nothing fails unless its count allows none.
- **Nothing is written unless every count holds**, and the run stops at the first that does not,
  exit 2:

  ```
  $ quaff -e 'replace string "response" with "reply" expect 3'
  docs/notes.md:4:25-4:32: response
  src/app.py:6:29-6:36: response
  src/app.py:10:16-10:23: response
  src/app.py:12:12-12:19: response
  src/app.py:12:37-12:44: response
  quaff: -e expression 1, at character 1: expected exactly 3 matches of "response" to replace, found 5; nothing was written
  [exit 2]
  ```

- **Every edit is written at the end of the run, or none is.**  Each file is written in place, so
  its hard links, owner and permissions are kept, and every file is checked for writing before any
  is written: one that cannot be written stops the run with nothing changed, exit 7.  If a write
  fails partway, every file already written is put back as it was, and the message names any that
  could not be.
- **A file changed by anyone else after quaff read it is not written over.**  Just before
  writing, quaff checks every file it is about to edit against what it was when read, and if any
  has changed, or been removed or renamed, the run is refused, exit 6, naming the file, and
  nothing is written; run quaff again to edit the files as they are now.  A change is seen even
  when it keeps the file's size and its modification time is put back afterwards, as `cp -p` or
  a restore from backup does.  Saving a file without changing it, or changing only its
  permissions, is not a change.  A file that cannot be checked stops the run, exit 7, with
  nothing written.  **Only the moment between the check and the write is left**: another
  program writing a file in that moment, after it is checked, can still have its change written
  over.
- **Two gaps remain in writing itself.**  If quaff is killed, or the machine loses power, while it
  is writing, a file can be left half-written.  And quaff does not yet flush what it writes to
  disk, so a power loss soon after a run that succeeded can lose its edits, all of them or only
  some files.
- **A later statement sees an earlier edit**: after `replace string "subtotal" with "net" expect
  3`, a `find "net"` counts the three new matches.
- **Every byte outside the matches is kept**, line endings included, mixed ones too.  The text is
  [joined, broken and anchored](#joining-line-breaks-and-anchors) as in a `find`, and a `$^` in
  the replacement writes the file's own line ending: the one ending the line the match starts on,
  the last one before it when that line has none, or LF in a file with none.  An anchor in the
  replacement is an error, since it matches rather than writes.
- **A file is written back in its own encoding**, a byte-order mark and a declared encoding
  included.  One of [unknown encoding](#encodings) is never edited: its possible matches are
  noted, and do not count towards the `expect`, so a replace counts what the same `find` would.
  If a file's encoding cannot hold the replacement, or spells it more than one way, the run is
  refused, exit 9, naming the file, and nothing is written.
- **A replace that would break a file with structural support that parsed is refused**, exit 9,
  naming the file and where it would no longer parse, and nothing is written.  Such a file that
  did not parse before is still edited, since a textual edit needs no parse.

## Structural search

A structural pattern is code with holes in it, matched by the shape of the code rather than its
text: `-p PATTERN`, or a backticked operand in a script.  It applies to files in the languages
listed under [Which files](#which-files).

```
$ quaff -p 'return $x'
src/app.py:10:9-10:34: return response.error(404)
src/app.py:12:5-12:46: return response.ok(render(user, response))
src/app.py:16:5-17:32: return lookup(request.args["id"], default=None,)
src/totals.py:4:5-4:25: return subtotal + tax
src/totals.py:8:5-8:31: return price - price * rate
quaff: 1 text-tier file not searched for structural patterns, which apply only to files with structural support
[exit 0]
```

A pattern can be **one decorator alone**, `@cache` or `@retry($n)`, which matches any decorator of
that shape, whatever it decorates.  Several decorators alone are refused, exit 3: write one
statement for each, or the definition they decorate after them.

### Holes

| hole | matches |
| --- | --- |
| `$name` | any one node - an expression, a statement, an argument, a parameter, a name - bound to `name` |
| `$_` | any one node, bound to nothing |
| `$name...` | one or more consecutive items of one list - arguments, elements, parameters, statements - bound to `name` |
| `$...` | one or more consecutive items of one list, bound to nothing |
| `$~name...` | zero or more consecutive items of one list, bound to `name` |
| `$~...` | zero or more consecutive items of one list, bound to nothing |
| `$~name` | zero or one node, bound to `name` |
| `$~_` | zero or one node, bound to nothing |

**A hole without `~` always matches something, never nothing**, so a pattern that seems to work
while capturing nothing cannot hide a mistake.  One that may match nothing says so in its
spelling: [Holes that may be empty](#holes-that-may-be-empty).  **A hole's name is ASCII
letters, digits and `_`, not starting with a digit**, whatever language the code is in, as a name
is everywhere in a script: a hole is quaff's, not the language's.  `$é` is refused, exit 3, where it would be
code, and is literal text inside a pattern's string or comment, as any `$` there is.

**One hole among a list's items is one item.**  `f($x)` does not match `f(1, 2)`, `def $f($p)`
does not match a function of two parameters, and `lambda $p: $b` does not match `lambda q, r=1:
q`; `lambda $p...: $b` matches both.

**A sequence hole stands only as items of a list.**  Which places are lists is the language's.
In Python they are a block's statements, a call's arguments, the parameters on one side of a `/`
or a `*`, the elements of a list, tuple or set, a dict's entries, an assignment's targets, a `del`'s targets, an
import's names, a `global`'s or `nonlocal`'s names, a `with`'s items, the operands of one `and`
or `or`, the operands of a comparison, a comprehension clause's `if` conditions, type
parameters, and the parts of a sequence, class or alternative pattern in a `case`.  Where the
code holds one node - an assignment's value, a subscript, an `assert`'s test, a keyword
argument's value - a sequence would take whatever optional syntax follows it there too, so
`$t = $v...` would match `t = u = 1` with `$v...` as `u = 1`.  Such a pattern is refused, exit 3.

**A list is where the code holds any number of items in one place, as the language's syntax
has it**, and a sequence takes the operators between the items it takes.  `x < y == z` is one
comparison of three operands, so `$a < $b...` matches it with `$b...` as `y == z`, and matches
`x < y` too.  `x + y + z` is `(x + y) + z`, two sums of two operands each, so its operands are
no list and `$a + $b...` is refused.

**A sequence also takes what divides a list at its edge**, where a language's syntax divides one
list's items into runs without that being an item, as Python's `/` and bare `*` divide a
definition's parameters.  It takes such a divider between the items it takes, as it takes the
operators there, and at either edge too, so a pattern need not spell it: `def $f($p...): $...`
matches `def f(a, /)` and `def f(*, b)`, with the divider in what `$p...` captures, so writing it
back keeps it.  A sequence still takes at least one item, and a hole for one node takes none,
but one that may be empty may take a divider alone: `def $f($~p..., a): $...` matches
`def f(*, a)`.

**Two sequence holes may not stand together in one list**, since nothing says how many items
each takes: `f($a..., $b...)` is refused, exit 3, as two sequences together are in a run of
statements.  Code between them bounds each, so `f($a..., x, $b...)` is fine, and so is
`def $f($a..., *, $b...)`.

```
$ quaff -p 'log.info($msg, $...)'
src/app.py:11:5-11:34: log.info("user %s", user.name)

$ quaff -p 'render($u, $_)'
src/app.py:12:24-12:45: render(user, response)

$ quaff -p '$f($args...)' src/totals.py
src/totals.py:2:16-2:48: sum(item.price for item in items)
```

**A name used twice must match the same code each time**, compared as code, so layout does not
matter:

```
$ quaff -p 'same($x, $x)' play
play/nested.py:2:1-2:16: same(a + b, a+b)
```

The same holds whatever role the name plays: `$x = $o.$x` matches `name = self.name`.  And it
holds across nodes: `f($a..., 0, $b...) + g($a...)` matches `f(1, 0, 2, 0, 3) + g(1, 0, 2)`,
`$a` taking `1, 0, 2` in `f` because `g` holds that, though `1` alone would let `f` match by
itself.

**A hole is only a hole in code.**  A `$name` inside a string literal or a comment in the pattern
is literal text, while one in an f-string's `{...}` field is a hole:

```
$ quaff -p 'greet("$name")' play/more.py
play/more.py:5:1-5:14: greet("$name")
```

That matches only the literal string `"$name"`.

**Refused patterns** are a script error, exit 3, before any file is read, placed where in the
pattern the fault is:

```
$ quaff -p '$x'
quaff: -p, at character 1: the pattern is only holes, so it has no shape to match: write the code around them, as in "handle_request($a, $b)"
[exit 3]

$ quaff -p 'f($_...)'
quaff: -p, at character 3: "$_..." is not a hole: a sequence that binds nothing is written "$..."
[exit 3]

$ quaff -p 'f($x, $x...)'
quaff: -p, at character 7: "$x" is used for one node and, here, for a sequence: a name is one or the other, so give the sequence a name of its own
[exit 3]

$ quaff -p '$t = $v...'
quaff: -p, at character 6: "$v..." stands where the code holds one node, not a list of them, so it cannot be a sequence: it would take whatever follows it there as well, as "$t = $v..." would match "t = u = 1" with "$v..." as "u = 1".  Use a hole for one node, "$v"
[exit 3]

$ quaff -p 'f($a'
quaff: -p, at character 5: the pattern is not Python: unexpected EOF while parsing
[exit 3]
```

A pattern with no code at all, only whitespace or comments, is refused too, and so is one that
starts or ends a run of statements with a sequence hole, puts two sequences together in any list or
a sequence where the code holds one node, or whose search could grow faster than the square of a
block's or list's length ([Runs of statements](#runs-of-statements)).  So is a hole inside a name
the language reads as one, such as Python's dotted module name: `import $m` is a hole for the whole
name, but `import a.$m` is refused, since `a.m` is one name, not two.

**A pattern is parsed as a file is, so it starts at the left margin.**  In Python, code copied
from inside a function keeps its indentation, which Python refuses at the start of a file, and so
does quaff:
`-p '    f($x)'` is refused with `Unexpected indentation`.  Take the indentation off; a pattern
matches the same code at any depth.

### Holes that may be empty

**A `~` after the `$` makes a hole that may match nothing**, so one pattern answers a question
whether there are some or none: `$f($~args...)` is every call, with arguments or without, where
`$f($args...)` misses `done()`.

```
$ quaff -p '$f($~args...)' play/more.py
play/more.py:1:1-4:1: call(  # the first argument first, second, )
play/more.py:5:1-5:14: greet("$name")
play/more.py:6:10-6:17: range(3)
play/more.py:9:5-9:10: done()
```

- **Where it matches nothing, the separator beside it goes too**: `f(1, $~a...)` matches `f(1)`
  as well as `f(1, 2)`.  So does what the language leaves out when it holds nothing: in Python,
  `class $c($~bases...): $...` matches `class C:`, which Python reads as `class C():`.  A
  separator goes only where what stands on either side of the hole is alike, so that leaving it
  out with either leaves the same code: `a < $~b < c` matches `a < c`, but `a < $~b == c` is
  refused, since without `b` one of its operators would join `a` and `c`.  A divider is never a
  separator, so `def $f(a, /, $~b): $...` matches `def f(a, /)` and not `def f(a)`.
- **It takes something where it can, left to right, and nothing only where it must.**  It binds
  what the same hole without `~` would wherever that matches, so adding a `~` adds matches and
  never changes what an existing match captures: `f($~x, $~y)` over `f(1)` binds `$x` to `1` and
  `$y` to nothing.
- **A name that matched nothing is written back as nothing**, taking its separator in the
  rewrite with it ([Replacing code](#replacing-code)).  A rewrite and a `where` write the name
  `$name`, without `~`: the `~` belongs where the pattern binds it.  To a `where`, a name that
  matched nothing is empty text, and matches no pattern.
- **It stands only where the code can do without it**, or it would never match nothing: `$t =
  $~v` would leave `$t =`, which is not Python, and is refused, exit 3, as is `$a + $~b`, whose
  rest is no sum.

  ```
  $ quaff -p '$t = $~v' play
  quaff: -p, at character 6: "$~v" may be empty, but the code cannot leave out what stands there without changing what is around it, so it would never match nothing: write "$v", which matches something there, or put the hole where the code can do without it, such as among a call's arguments
  [exit 3]
  ```

- **A `~` hole at the start or end of a run of statements is refused**, exit 3: every match that
  took a statement there would be found again from the next statement without it.  **Nor may two
  sequences have only `~` holes between them**, which divide nothing where they are empty.
- **In quoted text, `$~name` is textual capture, which is not in this build**, exit 5, as `$name`
  between quoted pieces is.

### Items found by their name

**An item whose place means nothing is found by its name, wherever it stands.**  Where a
language gives an item's place among its neighbours no meaning, such as a keyword argument in a
Python call, a pattern that writes the item's name finds it in any place, and the pattern's other
items match what is left, in order.  So a sequence on either side of it takes the rest:

```
$ quaff -p 'lookup(default=$d, $...)' src/app.py
src/app.py:16:12-17:32: lookup(request.args["id"], default=None,)
```

`lookup($..., default=$d)` means the same, and `f(a=$x, b=$y)` matches `f(b=2, a=1)`.  Every
item is still spelt, by a hole if nothing else: `f(a=$x)` does not match `f(a=1, b=2)`, and a
sequence still takes one item or more, so `f($..., a=$x)` does not match `f(a=1)`.  An item whose
name is a hole, `f($k=1)`, could be any item, so it keeps its place.  Which items each language
finds by their name is listed under [Which files](#which-files).

**An item found by its name divides nothing**, since it is not where it is written, so two
sequences with only such items between them stand together, and are refused, exit 3:

```
$ quaff -p 'lookup($a..., default=$d, $b...)' src/app.py
quaff: -p, at character 27: "$b..." stands with another sequence in the same list, since what is between them is found by its key wherever it stands, as a keyword argument with its name written is, and so divides nothing: use one sequence, as in "f($..., key=$v)", which finds the key in any place
[exit 3]
```

**A name used in an item found by its name that holds a sequence may not be used in an item
before it** in the same list, such as `g([$a...], k=[$a...])`, refused, exit 3.  The item found
by its name is matched first, and the sequence in it could bind the name in more than one way,
which the search would not try again for the items before it.  Give one of the two a name of its
own.

### What takes no part in a match

**Comments, whitespace, line breaks and indentation:**

```
$ quaff -p 'call(first, second)' play/more.py
play/more.py:1:1-4:1: call(  # the first argument first, second, )
```

**Nor does anything else the code's meaning does not depend on**, which each language decides
for itself: a bracket, a comma or a separator that changes nothing in one language may change
the meaning in another, and then it takes part there.  What Python leaves out is listed under
[_Python_](#python).

**Operators do take part.**  `$a + $b` matches `subtotal + tax` but not `price - price * rate`.
The same goes for `<` and `>`, and `not` and `-`.

### Strings

**A string matches by its content**, what lies between its quotes as written.  Its quote style
and prefix take no part, and the parts of an implicit concatenation are joined:

```
$ quaff -p '"abc"' play
play/nested.py:6:5-6:12: "ab" "c"
play/nested.py:7:5-7:9: 'abc'

$ quaff -p "log.info('user %s', \$v)"
src/app.py:11:5-11:34: log.info("user %s", user.name)
```

**Escapes are compared as written**, not decoded: `"\n"` matches `r"\n"`, both being a backslash
and an `n` in the file.

### Matches inside matches

**A match inside another match is reported as a match of its own**, so a search counts every
place the shape occurs:

```
$ quaff -p 'wrap($x)' play
play/nested.py:1:1-1:13: wrap(wrap(1))
play/nested.py:1:6-1:12: wrap(1)
```

### Runs of statements

**A pattern of several statements matches them standing together in one block.**  A sequence hole
between two fixed statements takes as few statements as it can, and never reaches into another
block - an `else:` clause, or a nested `if` body:

```
$ quaff -p 'open_db()
$body...
close_db()' play
play/nested.py:9:1-11:10: open_db() a = 1 close_db()
```

From each place a run can start it is matched separately, so with `w()` twice before `x()` twice,
`w()` then `$mid...` then `x()` gives two overlapping matches, and a search reports both.

**A sequence hole may not start or end a run of statements.**  Nothing would bound it on that
side, so it would reach the edge of its block - at a module's top level, most of the file - in a
single match that every count agreed with:

```
$ quaff -p 'open_db()
$rest...' play
quaff: -p, at character 11: "$rest..." ends the pattern's statements, so nothing bounds it and it would take every statement to the end of the block: put a statement after it, so that code stands on both sides, as "$body..." does between "open_db()" and "close_db()" on lines of their own
[exit 3]
```

A sequence inside one node is bounded by it, so `def $f():` with `$body...` as its body, or
`f($first, $rest...)`, is fine.

**Two sequences may not stand together in a run of statements**, any more than in any other
list, since nothing says how many statements each takes:

```
$ quaff -p 'open_db()
$a...
$b...
close_db()' play
quaff: -p, at character 17: "$b..." is the next item after another sequence in the same list, so nothing says how many items each takes: use one sequence, or put an item between them
[exit 3]
```

**A search may depend on two places at once where it can go more than one way, but not three.**
Such a place is where a sequence stops, and, in a run of statements, where the run starts.  A
sequence named twice is fine: `w()`, `$a...`, `x()`, `$a...`, `y()` depends on where the run starts
and where the first `$a...` stops.  So is a name bound in one statement and used in a later one.
Inside a node, which starts where it stands, `f($a..., 0, $b...) + g($a..., x, $b...)` is fine too,
since one stop divides `f`'s arguments between `$a` and `$b`.  Places in lists that share no name do
not add up, since neither changes what the other is matched with: `f(g($a..., x, $a...), h($b..., y,
$b...))` is accepted.  Each place multiplies the work of a search by the length of the block or list
it stands in, so a third is refused rather than left to make a search slow on a long file:

```
$ quaff -p 'open_db()
$a...
commit()
$b...
close_db()
$a...
commit()
$b...
close_db()' play
quaff: -p, at character 26: "$b..." makes a search depend on a third place at once where it can go more than one way - where a sequence stops, or where a run of statements starts - and each such place multiplies the work of a search by the length of the block or list it stands in, so a pattern may depend on two: give one of the names used twice a name of its own
[exit 3]
```

Every pattern that is accepted searches each block or list in time at most proportional to the
square of its length, and usually in proportion to its length, whether the sequences stand in a
run of statements or inside a node.

### Which files

**Structural patterns apply to files in the languages quaff parses**, each decided by the file's
name alone:

| language | files |
| --- | --- |
| Python | `.py`, `.pyi`, `.pyw` |

A file in one of these has structural support.

- **Any other file is not applicable**: it is never matched as text instead, and never an error.
  A note counts those not searched, as in every example above.
- **When no file in scope has structural support, the run says so** rather than reporting
  nothing found:

  ```
  $ quaff -p 'return response.ok($x)' docs
  quaff: no file in scope has structural support; 1 text-tier file not searched, so `return response.ok($x)` was not searched for
  [exit 1]
  ```

  When files with structural support are in scope but none could be searched, because every such
  file is binary, it says `no file in scope with structural support could be searched`, and
  counts the binary files.
- **A file with structural support that quaff cannot parse refuses the whole run**, exit 9,
  before anything is printed, because a count that silently skipped a file could not be trusted:

  With a directory `broken/` beside `play/` holding only this file:

  ```python
  # broken/bad.py
  def broken(:
  ```

  <!-- check: with broken/bad.py -->
  ```
  $ quaff -p 'wrap($x)' broken
  quaff: refused: 1 file in scope cannot be parsed, so a structural search cannot count matches in it:
    "broken/bad.py": line 1, column 12: Expected a parameter or the end of the parameter list
  To search without it, leave it out of the statement: with `in`, with `where not FILE matches`, such as where not FILE matches "broken/bad.py", or project-wide by listing it in .ignore
  [exit 9]
  ```

  A textual search over the same files still runs, since it needs no parse - but not in a run
  that also holds a structural pattern, since the refusal stops the whole run.  A file its
  language itself refuses to read does not parse either.  A binary file, one with a NUL byte in
  its first 8000 bytes, is skipped and counted with the binary files instead, as any binary file
  is.

#### Python

- **A Python file is read as Python reads it**: in the encoding its coding line declares, or
  UTF-8.  An `.editorconfig` or git attribute that says otherwise does not change that, because it
  does not change what Python runs.
- **A Python file Python refuses to read cannot be parsed**: a bad encoding declaration, or a
  byte its encoding does not have.  Nor, to quaff, can one in an encoding Python reads and quaff
  does not, such as GBK.  Either refuses a structural search, as above.

**A dict's entries are a list**, each `key: value` or `**mapping` one entry, so a hole can stand
for an entry and a sequence for several: `{"k": $v, $...}` matches a dict whose first entry has
the key `"k"`, `{$..., "k": $v, $...}` one where it stands between others, and `{$e, "k": $v}`
one of two entries ending with it.  Python keeps a dict's order, so its entries match in order
and are not found by their keys: finding `"k"` wherever it stands takes four statements, first,
between, last and alone: `{"k": $v, $...}`, `{$..., "k": $v, $...}`, `{$..., "k": $v}` and
`{"k": $v}`.  A hole alone in braces, `{$e}`, is a set of one element, as Python reads `{x}`.

**A `/` or a bare `*` among a definition's or a lambda's parameters divides them** without
being a parameter, so a sequence takes one at its edge ([Holes](#holes)): `def $f($p..., b):
$...` matches `def f(a, /, b)` and `def f(a, *, b)`, `$p...` taking `a, /` and `a, *`.  A `*`
before a name, `*args`, is part of that parameter.

**A keyword argument with its name written is found by its name**, wherever it stands among a
call's arguments ([Items found by their name](#items-found-by-their-name)).  Python refuses a
positional argument after a keyword argument, but a pattern may put a hole there, since a hole
stands for arguments of any kind: `f(a=1, $x)` matches `f(b=2, a=1)`.  A keyword argument whose
name is a hole, `$k=1`, and an unpacked mapping, `**kwargs`, keep their places.

**In Python, what Python's own tree of the code does not record takes no part in a match:**

**A trailing comma before a closing bracket**, the one formatters add when they split a call
over lines.  `lookup($key, default=None)` matches `lookup(request.args["id"],
default=None,)`.

**A semicolon between statements**: `x = 1` then `y = 2` on two lines in a pattern matches
`x = 1; y = 2`.

**Redundant parentheses**, those that only wrap an expression, but not parentheses that change
the meaning, since those change the tree:

```
$ quaff -p '($a + $b) * $c' play
play/nested.py:4:5-4:19: ( (a + b) ) * c

$ quaff -p '$a + $b * $c' play
play/nested.py:5:5-5:13: a + b * c
```

`$a + $b * $c` does not match `( (a + b) ) * c`, because there `a + b` is multiplied by `c`.

**A tuple's or a generator's own parentheses** take no part either, since they are only how it
is written: `return $a, $b` matches `return (a, b)`, and `h(q for q in r)` matches
`h((q for q in r))`.  Where they change the meaning the shape changes too, so `f(($a, $b))`, a
call with one tuple argument, does not match `f(a, b)`, a call with two.  Nor do the parentheses
around a `from` import's names, `from x import (a, b)`, around a `with` statement's items, `with
(open(p), open(q)):`, or of a class with no bases, `class A():`, which Python records no more
than it does a tuple's.

**Redundant parentheses round a `case` pattern** take no part, as round an expression: `case 0
as z:` matches `case (0 as z):`, and `case 0:` matches `case (0):`.  **Nor do a sequence
pattern's own brackets, round or square, or a comma after its last element**, since Python reads
them all as one pattern: `case $a, $b:` matches `case (a, b):`, `case [a, b]:` and `case [a,
b,]:`, and `case [$a]:` matches `case (a,):` and `case a,:`, but not `case (a):`, which is no
sequence.  `case ():` and `case []:` match each other.  What stays is what changes the pattern: a
class pattern's argument brackets, `case P(a):`.

## Replacing code

``replace `PATTERN` with `CODE` expect COUNT`` replaces every match of a structural pattern with
the code after `with`, in which the pattern's holes stand for what they captured.  Everything a
[textual replace](#replacing-text) promises holds: an edit says how many it changes, nothing is
written unless every count holds, every edit is written at the end of the run or none is,
`--dry-run` writes nothing, a file is written back in its own encoding, and a replace that would
break a file that parsed is refused, exit 9.

With this file beside the others:

```python
# src/store.py
def load(path):
    log("loading %s", path)
    with lock:
        data = read(path)
        check(data)
    return data


def save(path, data):
    log("saving %s to %s", data,
        path,)
    write(path, data)
```

<!-- check: with src/store.py -->
```
$ quaff --dry-run -e 'replace `log($msg, $args...)` with `logger.info($msg, $args...)` expect 2'
src/store.py:2:5-2:27: log("loading %s", path)
src/store.py:10:5-11:14: log("saving %s to %s", data, path,)
quaff: dry run: 2 matches in 1 file would be replaced; nothing was written
[exit 0]
```

**A rewrite is built from two sources only.**  A hole writes back the source it captured,
exactly as written, the brackets that only wrap it included; everything else comes from the
template, exactly as written, its comments included.  Layout the template does not decide - line
breaks and comments inside a bracket, where they mean nothing - is the file's: `$args...` keeps
everything between the arguments it captured, and `$a, $b` keep the line break between the two
arguments where the template's `, ` stands.  The same goes for two holes in one expression
outside a bracket, where a line break can only be one a
backslash continues, or one a bracket round the whole match makes meaningless: ``replace
`$a + $b` with `$a + $b` expect any`` over `x = aaa \` then `+ bbb` on the next line keeps the
continuation, unless the rewrite takes away the bracket that made the line break safe.  Where the
code between two holes changes, or the code between a hole and the start or end of the match,
only what changed is written from the template, and the rest keeps the file's layout, with the
template's spacing within a line beside a token that changed: ``replace `$a + $b` with
`$a - $b` expect any`` over the same file changes only the second line, ``replace `f($x, $y)`
with `g($x + $y)` expect 1`` over a call split after its comma keeps the split, and ``replace
`$a in $b` with `$a not in $b` expect 1`` over `(a` then `in b)` on the next line writes
`not in` on the second line.  The brackets among that code may change too: ``replace `$x[$i]`
with `$x.get($i)` expect 1`` over `y = d \` then `[k]` keeps the continuation.  A line break
deleted code leaves with nothing after it goes with that code.  The same rule keeps a hole
beside an item the template writes, where the file has an item there: ``replace `f($a..., 3)`
with `f($a..., 4)` expect 1`` over a call written one argument to a line changes only the last
argument's line.  A rewrite that reorders holes keeps the layout between the places they fill,
whichever hole fills each, but not a comment there, which was written about the code beside it:
such an edit is refused, as any that would drop a comment is.
Between two statement holes the template writes one after the other, and between a header and
the hole that writes its block's first statements, the file's blank lines stand, before the
template's own indentation: rewriting a class as `$a...` then `$b...` keeps the
blank line between two methods.  Where the template writes a blank line there itself, its own
layout stands instead.

- **A name the pattern does not bind is an error**, exit 3, before any file is read: `$_`, `$...`,
  a typo, or a name the pattern spells as a sequence written as one node, or the other way round.
  A name the pattern binds with `~` is written without it, `$name`; `$~name` is an error.  Such a
  name may write nothing, so it is an error too where the code cannot do without it, as in
  `x = $name`, before any file is read.
- **A name that matched nothing writes nothing**, and in code takes with it the separator beside
  it, items side by side going together: ``replace `f($~a...)` with `g(0, $a...)` expect 1``
  writes `g(0)` over `f()`.  Where that leaves something the language writes no differently
  without, it goes too where the file wrote none: a class's empty brackets in Python go over
  `class C:` and stay over `class C():`, a comment inside them included.
- **In a string, an f-string's or t-string's literal part, or a comment**, `$name` and `${name}`
  write the captured source text, quotes and all, as text: in a string, whatever it would
  otherwise read as its end or as code - a quote, a backslash, a line break in a one-line string,
  a brace in an f-string - is escaped, and a note says so.  A name runs to the end of its
  letters, digits and `_`, so `"$name_id"` is the name `name_id`; `"${name}_id"` separates them.
  A name that runs on into a letter outside ASCII, `"$nameé"`, is refused, as `$é` is.  A `$`
  before anything but a name or a brace is text, as in `"costs $5"`, and a literal `$` before a
  name is written as Python writes it, `"\x24HOME"` or `'$' 'HOME'`.  With this file:

  ```python
  # app.py
  from compat import deprecated, warn

  old_name = 1

  deprecated(old_name)
  ```

  <!-- check: with app.py; then app.py -->
  ```
  $ quaff -e 'replace `deprecated($name)` with `warn("$name is deprecated")` expect 1'
  app.py:5:1-5:20: deprecated(old_name)
  quaff: replaced 1 match in 1 file
  [exit 0]
  ```

  leaves:

  ```python
  # app.py
  from compat import deprecated, warn

  old_name = 1

  warn("old_name is deprecated")
  ```

  Inside braces only a bound name may stand, so `${name|upper}` is refused as a value filter
  this build does not have, exit 5.
- **A sequence around an item found by its name writes the items it took, without that item**,
  and without what separated it from the item before, since the item was found wherever it
  stood.  The rewrite writes the found item where the template puts it.  With this file:

  ```python
  # calls.py
  run(cmd, timeout=5, check=True)
  run(cmd, check=True)
  ```

  <!-- check: with calls.py; then calls.py -->
  ```
  $ quaff -e 'replace `run($args..., timeout=$t)` with `run($args..., timeout=10)` expect 1'
  calls.py:1:1-1:31: run(cmd, timeout=5, check=True)
  quaff: replaced 1 match in 1 file
  [exit 0]
  ```

  leaves:

  ```python
  # calls.py
  run(cmd, check=True, timeout=10)
  run(cmd, check=True)
  ```

  A template may put a hole after a keyword argument, or among a dict's entries, as a pattern
  may, and the edit is refused only where what it writes is not Python.  Here it would write
  `cmd`, a positional argument, after `check=True`:

  <!-- check: with calls.py -->
  ```
  $ quaff -e 'replace `run($args..., check=$c)` with `run(check=$c, $args...)` expect 2'
  quaff: refused: the edit would leave 1 file that parses unparseable, so nothing was written:
    "calls.py": line 1, column 17: Positional argument cannot follow keyword argument; changed by the replace at -e expression 1, at character 1
  Change the replacement so that the file still parses, or leave it out of the statement: with `in`, with `where not FILE matches`, such as where not FILE matches "calls.py", or with a narrower scope on the command line
  [exit 9]
  ```

  A comment in what the sequence left out is in no capture, and refuses the edit as any such
  comment does.
- **Indentation is derived, never written.**  A template's later lines take the indentation of the
  block the match is in, each level of the template's own a level as the file indents there: as
  the match's own block is indented, or failing one the block it stands in, or failing both the
  file's first indented block.  So a block indented by three spaces, or by spaces in a file whose
  first block uses tabs, keeps its indentation, and a block the rewrite adds round a match
  follows the block around it.  Captured statements moved to another
  depth are shifted with them, except the lines of a multi-line string, which are part of its
  value.  A captured value that continues a line, inside a bracket or after a backslash, keeps
  its lines as written, since their indentation says nothing of depth: a call's arguments one to
  a line keep theirs when the call is rewritten round them.  So unwrapping a block is a replace,
  here over `src/store.py` above:

  <!-- check: with src/store.py; then src/store.py -->
  ```
  $ quaff -e 'replace `with lock:
      $body...` with `$body...` expect 1'
  src/store.py:3:5-5:19: with lock: data = read(path) check(data)
  quaff: replaced 1 match in 1 file
  [exit 0]
  ```

  leaves `data = read(path)` and `check(data)` at the function's own level:

  ```python
  # src/store.py
  def load(path):
      log("loading %s", path)
      data = read(path)
      check(data)
      return data


  def save(path, data):
      log("saving %s to %s", data,
          path,)
      write(path, data)
  ```

  Nothing else is reformatted: a project's formatter does the rest.
- **Statements that share a line are given lines of their own where they need them.**  A
  statement can follow a semicolon, or, in Python, a block can be written on its header's line, as
  in `if ready: start(); log()`.  What a rewrite writes there may be more than one line, or start
  with a statement that holds a block, which cannot follow a semicolon or a colon.  It may also
  end with such a statement or with a comment, which nothing can follow on its line.  Then the
  code around it is laid out so that every statement stays in the block it was in.  A block on
  its header's line moves to lines of its own, indented under the header by the file's indent
  unit.  A semicolon before the match becomes a line break where the rewrite starts a block, and
  one after it where the rewrite ends one.  With this file:

  ```python
  # ready.py
  def run(ready):
      if ready: start(); log()
      done()
  ```

  <!-- check: with ready.py; then ready.py -->
  ```
  $ quaff -e 'replace `start()` with `check()
  start()` expect 1'
  ready.py:2:15-2:21: start()
  quaff: replaced 1 match in 1 file
  ```

  the block under `if ready:` moves to lines of its own:

  ```python
  # ready.py
  def run(ready):
      if ready:
          check()
          start(); log()
      done()
  ```

  and `log()` is still only called when `ready` is.  A rewrite of one line of simple statements
  leaves the line as it is.  The same goes for statements a hole captured: ``replace `def
  $f($p...): $b...` with `def renamed($p...): $b...` expect 1`` over a function whose body is on
  lines of its own writes that body indented under the new header, not after its colon.
- **Line breaks are the file's own**: each line break the template writes is spelled as the
  file's line ending where the match stands, as `$^` writes one in a textual replace, except one
  inside a string, which is part of its value.
- **A trailing comma survives the edit, or goes with its bracket.**  A pattern matches a bracket
  whether or not it ends with a comma, so the template cannot say what becomes of one, and a
  formatter reads it as asking for one item to a line.  It is carried to the bracket in the rewrite
  that holds the same holes, in any order: ``replace `log($msg, $a, $b)` with `log($msg, $b, $a)`
  expect 1`` over `save` above leaves `log("saving %s to %s", path, data,)`, and ``replace
  `f($a, g($b))` with `h($a, k($b))` expect 1`` over `f(x, g(y,))` leaves `h(x, k(y,))`.  Brackets
  holding no hole correspond by their order.  Where the rewrite has no bracket holding what the
  comma's did, it deleted or split that bracket, and the comma goes with it: ``replace `wrap($x)`
  with `$x` expect 1`` over `wrap(a,)` leaves `a`.  Where the match has one bracket holding them
  and the rewrite wraps them in several, each inside the one before, the outermost stands where
  the match's did, and takes the comma: ``replace `f($x)` with `g(h($x))` expect 1`` over
  `f(x,)` leaves `g(h(x),)`.  A bracket a hole matched is the hole's, written back with its own
  comma or dropped with it, `$_` and `$...` included, and one the rewrite leaves empty has
  nothing for a comma to trail.
- **A bracket no node owns is kept**: the parentheses round the names a Python `from` import
  takes, or round a tuple, are layout a pattern ignores, so the template cannot write them, and
  where the file has them, they are put round the same items of the rewrite, with the layout
  inside them.
  ``replace `from m import $n...` with `from k import $n...` expect 1`` over an import whose names
  are parenthesised over several lines changes only its first line.
- **Layout at a bracket's edges is the file's** where the template writes none there: a call laid
  out one argument to a line stays so when it is renamed, and where the template writes layout of
  its own at an edge, it stands.
- **A comment at a bracket's edge goes with the bracket**: one just inside the opening bracket,
  before the first item, or after the last item and before the closing one, is carried to the
  rewrite's corresponding bracket as a trailing comma is, so rewriting
  `self.assertEqual(  # inputs are iterators` to itself changes nothing.  A comment is content,
  so where the rewrite deletes its bracket, or writes a comment of its own at the same edge, the
  edit is refused.
- **A match inside another's hole is rewritten first**, and the hole writes back the rewritten
  code: ``replace `f($x)` with `g($x)` expect 2`` over `f(f(1))` leaves `g(g(1))`, and unwrapping
  `with` blocks unwraps nested ones too.

**What cannot be done as written is refused**, exit 9, naming the file and where, and nothing is
written.  A replace whose count does not hold says so first, exit 2, as any edit does:

- **Matches that overlap outside each other's holes**: a run of statements tried from every start
  can overlap the next, and rewriting either would change the other, so a replace of them is
  refused, naming both.  Narrow the pattern so that its matches cannot overlap.
- **A trailing comma with no one place to go**: where the rewrite has some brackets holding the same
  holes as the comma's, but a different number from the match, more or fewer, and not one nested
  inside the next round a single bracket of the match's, so which one it belongs to is not known,
  or where the comma would change what the code means there, as in a
  bracketed expression, where it would make a tuple.  ``replace `max($a, $b)` with
  `($a if $a > $b else $b)` expect 1`` over a call to `max` that ends `y,` is refused.  Narrow the
  pattern so that it does not match there, or take the comma out first.
- **A comment in no capture the rewrite writes back**, which the edit would drop.  With this
  file:

  ```python
  # app.py
  config = load(
      path,  # the user's file
      strict,
  )
  ```

  <!-- check: with app.py -->
  ```
  $ quaff -e 'replace `load($p, $s)` with `load($s, $p)` expect 1'
  quaff: refused: the replace cannot be made as written in 1 file, so nothing was written:
    "app.py": line 2, column 12: the comment "# the user's file" is in the match but in no capture the rewrite writes back, so the edit would drop it: capture it with a sequence hole, such as $args..., or narrow the pattern so that it does not match here
  [exit 9]
  ```

  A comment on lines of its own before the first statement of a block goes with the hole that
  takes that statement, and one after a compound statement's header, on the header's line, is
  carried to the end of the line the rewrite writes before the block: so `class $c($b...):` then
  `$body...` rewrites a class whatever comments open its body.  Comments that go with the
  statements go to their depth too, wherever the rewrite writes them.  Where the rewrite writes the
  block on the header's line there is no such line, and a comment there refuses the edit.  A
  comment before an `elif`, `else` or `except` is in no hole's reach, so an edit that spells such
  a clause is refused wherever one has such a comment.
- **A value a literal cannot hold as text**: a raw string cannot escape its own quote, a comment
  cannot hold a line break, and a bytes literal holds ASCII only, so writing such a value would
  change more than the literal's text.
- **A capture the code around it would read as part of itself**: written back as text, `x + 1`
  where the rewrite says `$a * 2` would be read as `x + (1 * 2)`, so the code would mean something
  other than the rewrite says.  The same goes for a sign, `-$a`, an attribute, `$a.double()`, a
  call, `$f()`, a subscript, `$a[0]`, and a tuple written where one argument goes, `wrap($x)`
  over `return a, b`.  quaff does not add brackets of its own, since that would write something
  other than the rewrite; put brackets round the hole in the rewrite instead, as the message
  shows.  With this file:

  ```python
  # calc.py
  total = f(x + 1)
  ```

  <!-- check: with calc.py -->
  ```
  $ quaff -e 'replace `f($a)` with `$a * 2` expect 1'
  quaff: refused: the replace cannot be made as written in 1 file, so nothing was written:
    "calc.py": line 1, column 9: what $a captured, "x + 1", would not be code of its own where the rewrite writes it - it would be read together with what stands around it, so the code would mean something other than the rewrite says: put brackets round the hole in the rewrite, as in "($a) * 2"
  [exit 9]
  ```

  <!-- check: with calc.py; then calc.py -->
  ```
  $ quaff -e 'replace `f($a)` with `($a) * 2` expect 1'
  calc.py:1:9-1:16: f(x + 1)
  quaff: replaced 1 match in 1 file
  [exit 0]
  ```

  leaves:

  ```python
  # calc.py
  total = (x + 1) * 2
  ```

  A capture that stays one piece of code where it is written - a name or a call, say, or code in
  brackets of its own - needs none, and is written as it was.  A sequence hole cannot be kept
  whole by brackets, which would make its items one tuple, so it is refused with advice to write
  it where its items stand apart, as among a call's arguments.

- **Statements that need lines of their own where nothing gives the depth**: a block on its
  header's line has to be given lines of its own, but neither the file nor the rewrite indents
  any block, so the indent unit cannot be derived.  Write that block on lines of its own first,
  or the rewrite's statements on one line separated by `;`.
- **A statement that would end up in another block**: a check made after the edit, for any
  layout quaff could not give lines of its own, such as a block on its header's line after a
  backslash continuation.  Write that block on lines of its own, one statement to a line.
- **A `return`, `yield`, `await`, `async with`, `async for`, `break` or `continue` left outside
  what it needs**: Python parses each anywhere, but refuses to run `return` or `yield` outside a
  function, `await`, `async with`, `async for` or an asynchronous comprehension outside an
  `async` function, and `break` or `continue` outside a loop.  An `await` in a generator
  expression needs no `async` function, as in Python.  Unwrapping a function's
  body with ``replace `def f(): $b...` with `$b...` expect 1`` over a body that returns is refused
  for this reason.  Only what the edit writes is judged, so a misplaced one already in the file
  does not stop an edit near it.

## Deleting code

``delete `PATTERN` expect COUNT`` removes every match of a structural pattern.  It is a
[structural replace](#replacing-code) whose rewrite has no code, so ``replace `PATTERN` with ``
expect COUNT`` is the same edit, and everything a replace promises holds: the count, writing all
or nothing, `--dry-run`, and refusing a result that does not parse, exit 9.  Whichever way it is
spelled, it is reported as a deletion: `deleted 2 matches in 1 file`, and a refusal names the
delete.  A rewrite that is only a comment writes something, so it is a replace, and reported as
one.

With this file beside the others:

```python
# src/debug.py
import os
print(os.getcwd())  # noqa
connect(host, debug)
if ready:
    print(ready); go()
```

<!-- check: with src/debug.py; then src/debug.py -->
```
$ quaff -e 'delete `print($x)` expect 2'
src/debug.py:2:1-2:18: print(os.getcwd())
src/debug.py:5:5-5:16: print(ready)
quaff: deleted 2 matches in 1 file
[exit 0]
```

leaves:

```python
# src/debug.py
import os
connect(host, debug)
if ready:
    go()
```

A rewrite with no code says nothing of the code around a match, so a deletion takes what would
otherwise be left behind, and nothing else:

- **A match alone on its lines takes them whole**: the indentation before it, a comment after
  it, `# noqa` and `# type: ignore` included, and the line break.  Where blank lines stand both
  before and after it, the narrower run goes too, so the wider gap is left: deleting a function
  between two others leaves one gap, not two, and deleting a class's last method leaves the gap
  after the class.  At the start or the end of the file, the blank lines at that edge go, so the
  file neither starts nor ends with them.  At the start or the end of a block, the blank lines on
  its inner side go, so the block neither starts nor ends with them, and those after it, which
  part it from what follows, stay; where a comment stands between the match and the block's edge,
  indented at least as deeply as the match, the comment is the edge, and the rule between code
  applies.  A comment indented less is outside the block.  Otherwise, with blank lines on one side
  only, they stay.  A decorator is a match of its own, so ``delete `@retry($n)` expect 1`` takes
  the decorator's line and leaves the definition.
- **Otherwise it takes one separator its parent holds next to it**: the comma after a list item
  or argument, or the one before it where it is the last, and the semicolon after a statement
  sharing its line, or the one before it.  ``delete `debug` expect 1`` over
  `connect(host, debug)` leaves `connect(host)`; over `f(a, debug,)` it leaves `f(a,)`, keeping
  the trailing comma.  A comma is taken across a line break, since it separates the item from
  its neighbour wherever the lines fall: deleting `debug` from `f(a,` and `debug)` on the next
  line leaves `f(a)`.  A semicolon is taken only from the match's own line.  A comma that belongs
  to anything else is never taken, nor is a comma in a comment, or one with a comment between it
  and the match.
- **A match that takes neither its lines nor a separator must be a statement or an item** of a
  list, a tuple, or a call's or a class's arguments, which can simply be gone: `f(debug)` leaves
  `f()`.  Anywhere else it is refused, exit 9, since what is left can parse and
  mean something else: `x = debug + a` would leave `x =  + a`, `x = debug(1)` would leave
  `x = (1)`, `return debug` would leave `return`, and `{debug}` would leave `{}`, a dict.  Remove
  the whole of what holds it instead.  So deleting `b` from `g(a + b, c)` is refused: the comma
  after it is the call's, not the sum's.
- **A tuple left with one item stays a tuple**: a comma is written after the item, so deleting
  `"skip"` from `(test, "skip")` leaves `(test,)`, `x = a, b` without `b` is `x = a,`, and
  `d[a, b]` without `b` is `d[a,]`, keeping each a tuple as the code around it expects.  A list or
  a call left with one item needs no comma, and gets none.
- **A match takes the brackets that only wrap it**, so deleting `debug` from `f(a, (debug))`
  leaves `f(a)`.
- **Everything inside a match goes with it, comments included**, since they describe code that is
  gone, and so do the comment lines after a block it ends with that are indented into the block.
  A comment on any other line the match does not take stays, so the comment lines just above a
  deleted function, or after it at its own depth, are left where they are.
- **A block left empty does not parse**, so deleting the only statement in a body is refused,
  exit 9; quaff does not write `pass`.

**A rewrite that is only a comment** stands in place of the code, at its indentation, so
``replace `print($x)` with `# print($x)` expect 1`` comments a line out, leaving its own comment
after it as it was: `# print(x)  # why`.  It takes a separator as a deletion does, but never the
line, which stays, nor a comma from another line, which would join it to that line.  Where code
would follow it on its line, the comment would swallow that code, so the edit is refused, exit 9.

## What is searched

- **Files ignored by `.gitignore`, `.ignore` or `.git/info/exclude` are skipped.**  `.ignore`
  outranks `.gitignore`, which outranks `info/exclude`, and within each kind the nearest
  directory with a matching rule decides.  A `.gitignore` and `info/exclude` apply only inside
  a repository, so with no project only `.ignore` applies - until the search enters a
  repository, a submodule or one in a directory that is in no project, which keeps its own.
- **No ignore file above the project root is read**, and no git configuration, so a global
  excludes file does not apply.
- **Naming an ignored file or directory as the scope searches it anyway**, but every ignore rule
  beneath it still applies.
- **Hidden files are searched.**  Version-control metadata is not: `.git`, `.hg`, `.svn`, `.bzr`,
  `_darcs`, `.jj`, `.pijul` and `CVS`, at any depth.
- **Binary files are skipped and counted.**  A file is binary if a NUL is in its first 8000
  bytes, git's test, unless a byte-order mark or a declaration says UTF-16 or UTF-32.
- **Symbolic links are not followed, and FIFOs, sockets and devices are not read**; the run
  says how many it met.
- **An ignore-file line that cannot be parsed is skipped**, with a note naming the file and line.
  Anything else that cannot be read stops the run, exit 7, rather than answering short.
- **Files are searched in path order**, so the output is the same on every run.

## Encodings

**A file is searched in its own encoding**, decided by what declares it, never guessed from the
bytes.  The first of these that applies decides:

1. a byte-order mark;
2. the file's own declaration, where its language has one: a Python file's coding line, as
   Python reads it;
3. git's `working-tree-encoding` attribute;
4. `.editorconfig`'s `charset`;
5. the bytes being valid UTF-8.

- **In a known encoding**, the text searched for is encoded the way the file is, and a match
  starts and ends on a character.  Bytes that match inside a multi-byte character, as can happen
  in Shift-JIS, are not a match.  A character the encoding cannot hold matches nothing.
- **In an unknown encoding** - not valid UTF-8 and nothing declaring it - ASCII text is matched by
  its bytes, and each match is a **possible match**: reported by line, never counted, and the file
  is never edited.  Non-ASCII text is not searched there, and a note says so.  Declaring the
  file's encoding makes its matches certain.
- **A note may suggest an encoding** when the files of unknown encoding read cleanly in your
  locale's.  The locale never decides anything, since it describes your terminal, not the
  project.

## Output

**One line per match** on standard output:

```
src/app.py:16:5-17:32: return lookup(request.args["id"], default=None,)
```

- **`path:line:column-endline:endcolumn: text`**, the first and last character of the match,
  both inclusive.
- **Lines end at LF, CRLF or a lone CR.  Columns count characters from 1**, not bytes, so a
  Latin-1 file counts as an editor showing it as Latin-1 would.
- **The text is folded onto one line**: each line ending, with the indentation after it, becomes
  one space, so `return` and `value` on two lines never read as `returnvalue`.  It is printed in
  full.
- **With several queries, each query's matches print together**, in the order of the program.
- **Notes go to standard error, prefixed `quaff:`**: no matches, possible matches, files not
  searched and why, binary files skipped, skipped ignore-file lines, links not followed, fewer
  files searched at once than meant.  Anything not looked at, or looked at without certainty, is
  said.
- **A message names a pattern** quoted for text - `"TODO"`, with anchors outside the quotes as a
  script writes them, `^"x"$` - and in backticks for a structural pattern, `` `f($a)` ``.  In
  both, a line break is shown as `\n`, so a message stays on one line.
- **When standard output is closed**, as when piping into `head`, printing stops quietly, and
  assertions are still checked, so the exit status is still the answer.

## Exit codes

| code | when |
| --- | --- |
| 0 | every assertion held; or, with no assertion, something was found |
| 1 | nothing was found, and there was no assertion; not an error |
| 2 | an assertion failed |
| 3 | a usage error, a malformed script or pattern, an empty program, or a scope holding a double quote |
| 5 | a statement or construct this build does not have, or an output other than `-o text` |
| 6 | a file to be edited changed after quaff read it, or was removed or renamed, so nothing was written |
| 7 | an I/O error, naming the path and quoting the system's error; an `in` that names nothing there; or edits that could not be written, saying what was left as it was |
| 9 | a structural search needs a file quaff cannot parse, an edit would break a file that parses, a file's encoding cannot write a replacement, or a structural replace cannot be made as written - its matches overlap outside each other's holes, it would drop a comment, a trailing comma has no one place to go, a literal cannot hold a value as text, a capture would be read together with the code the rewrite writes around it, or a rewrite that is only a comment would swallow code after it on its line; or a delete would leave what holds a match without it: the script or the file must change first |

**A run that cannot give an answer - exit 3, 5, 6, 7 or 9 - prints nothing on standard output**, so
a partial answer never passes for a whole one.  Where several files cannot be read, the one named
is the first found, as it would be one file at a time, however many are searched at once.  The
whole program is read and checked before any file is looked at, so a script with an error
anywhere does not run at all.

## Peculiarities

Edge cases and decisions that are easy to trip over, with the reason for each.

- **After a replace, positions are in the file as edited.**  A statement after a replace sees its
  edits, so the lines and columns it prints are where the text is after them, which is where it
  will be once written - but not where it is on disk, even with `--dry-run`.
- **A structural statement with nothing in scope at all says only that no file has structural
  support**, as where a `where` leaves out every file.  With text-tier files in scope it counts
  them as not searched; with none, a count of none would say nothing, so it is left out.
- **A file's encoding is decided once, from disk.**  A replace that edits an `.editorconfig` or a
  `.gitattributes` does not change how the other files are read or written in the same run.
- **A file removed or renamed after quaff read it is a change, exit 6**, not an I/O error: what
  quaff would have written over is gone, so the run is refused as for any other change.
- **A match replaced by the same text counts as replaced**, towards the `expect` and the note,
  but changes no bytes, so nothing is written to its file.
- **What is refused follows the edited file's language**, not a list of kinds of code: a capture
  is refused only where that language would read it together with what the rewrite puts beside
  it.  In Python a leading minus binds less tightly than `**`, so `-1` written as `$a ** 2` is
  refused, since it would be read as `-(1 ** 2)`, while `$a * 2` is not; `($a) ** 2` is never.
- **A block on its header's line is laid out only where the rewrite needs it.**  Over
  `if ready: start(); log()`, a rewrite of `start()` that is one line of simple statements leaves
  the line on one line, and one of two lines moves the whole block, `log()` included, to lines of
  its own.  The statements before the match in that block go with it, on its first line.
- **A `return` already outside a function is the file's, not the edit's.**  A file can hold one
  that Python refuses to run, as a notebook's exported code can hold a top-level `await`.  An
  edit that writes it back through a hole is not refused for it.  Only one more of the same kind
  than what the edit wrote over held is refused.
- **Brackets round a tuple's hole keep it one tuple.**  ``replace `return $x` with
  `return wrap(($x))` `` over `return a, b` writes `return wrap((a, b))`, a call with one
  argument, where `wrap($x)` is refused, since it would be a call with two.

- **`-j 0` is refused, exit 3, rather than meaning no limit**, as it does to some tools: with
  no `-j`, quaff already searches up to as many files at once as the machine runs, so a higher
  limit would only start threads with nothing to run them.

- **`-j N` is a limit, not a number of threads to start.**  A run with `-j 8` over a few small
  files still searches them one at a time, as it would with no `-j`: the work, not the limit,
  decides how many of the threads allowed are worth starting.  Only the limit depends on the
  machine, so with `-j N` the number searched at once is the same on every machine.

- **An empty program is an error, not an empty answer.**  `-e "$CHECKS"` with the variable unset
  exits 3, naming the sources, rather than searching for nothing and exiting 1.
- **A quoted glob as the scope is not expanded.**  It is reported as not found, with a note that
  globs are not expanded; `in` takes globs.  A scope holding a double quote is refused, so that
  a pattern there can mean something later.
- **A glob's leading directory is where it is on disk, not text in the path as printed**: from
  `src/`, `"../"**` takes in `src/app.py`, printed `app.py`, and `"alias/"**` finds the files of
  `src` where `alias` links to it, printed under `src/`.  `FILE contains` is text anywhere in
  the path as printed, so `FILE contains "alias"` finds none of the files of `src`.
- **A star stays within one directory name**: `where not FILE matches *".txt"` leaves out only
  the `.txt` files at the top, and `**".txt"` every one.
- **The default scope is the current directory, not the project**: from a subdirectory, `:/`
  searches the whole project.
- **A script is UTF-8.**  Anything else is refused at its first byte that is not.  A leading
  byte-order mark is skipped, so locations count from the first visible character.
- **A possible match never decides an assertion**, so that a file quaff cannot read never blocks
  an answer about the files it can.
- **Structural matches inside matches are each reported**, so `f($x)` over `f(f(1))` is two
  matches.
- **A structural replace rewrites a match inside another's hole first**, but refuses, exit 9,
  matches that overlap otherwise, such as runs of statements that share some, though a `find` of
  the same pattern counts them, since rewriting one would change the other.
- **A rewrite drops what no hole captures**, layout and the template's spelling replacing it, but
  never a comment or a trailing comma: one at a bracket's edge is carried to the rewrite's
  matching bracket, one on a block's header line to the line the rewrite writes before the
  block, one opening a block goes with the statements after it, a comma goes with a bracket the
  rewrite deletes, a bracket no node owns, as
  round a Python `from` import's names, is kept round the same items, and any other comment in no
  capture refuses the edit.  A rewrite with no code is the exception: it
  [deletes](#deleting-code), and every comment inside the match goes with it.  A sequence hole
  captures everything between its first node and its last, and the whole of any bracket that
  only wraps one of them, except an item found by its name and what separated it from the item
  before.
- **A template's levels all take one step, read where the match stands**: the match's own block's
  where it holds one.  So a block the template wraps round a definition takes the step of the
  definition's body, not of the block the definition stands in: wrapping a method whose body is
  indented by two spaces in `if c:` indents the `if`'s body by two as well.
- **A trailing comma and a semicolon between statements are layout**, so `f($a, $b)` matches a
  call a formatter has split over lines and ended with a comma.
- **Implicitly concatenated plain strings are joined, but f-strings are not**: `"abc"` matches
  `"ab" "c"`, while `f"{a}{b}"` does not match `f"{a}" f"{b}"`, which `f"{$x}" f"{$y}"` does.
- **A tuple's parentheses are layout**, as CPython's tree has them: `a, b = f()` then
  `return (a, b)` returns the name it assigned.  So is a comma ending a tuple, `a, b,`, and so are
  the parentheses of `from x import (a, b)`, of `with (open(p), open(q)):` and of `class A():`.
  The comma of a one-element tuple is not, so `x[$a,]` matches `x[a,]` but not `x[a]`, and a
  name used twice still tells `a, (b, c)` from `(a, b), c`.
- **A self-documenting f-string field keeps its spacing**: `f"{v=}"` does not match `f"{v = }"`,
  since one prints `v=1` and the other `v = 1`.  Spacing in any other field takes no part.
- **A string's escapes are compared as written**, so `"\n"` and `r"\n"` match each other but not
  a string holding an actual newline.
- **A repeated hole name compares code, whatever role it plays**: an argument, a keyword, an
  attribute or a parameter.
- **`""" """` is a single space**: a fence trims its padding only from content of two characters
  or more, so a lone space survives.
- **A hole without `~` always matches at least one thing**, so `f($a...)` does not match `f()`,
  and `f($~a...)` does.
- **A `~` sequence between statements takes statements where it can**, as the same sequence
  without `~` would: over `w()`, `x()`, `w()`, `y()`, `x()`, the pattern `w()`, `$~mid...`,
  `x()` matches from the first `w()` to the second `x()`, `$~mid...` taking `x()`, `w()`, `y()`,
  rather than stopping empty at the first `x()`.  It is empty only where nothing it could take
  leaves a match.
- **A method call is a different shape from a plain call**: `handle_request($a, $b)` does not
  match `client.handle_request(a, b)`.
- **A run of statements never crosses into another block.**
- **A sequence hole may not start or end a run of statements**, because nothing would stop it
  short of the edge of its block, so one match would cover far more than the pattern spells.  Put
  fixed code on both sides of it.  So `return $x` then `$dead...`, every statement after a
  `return`, cannot be written.
- **A sequence hole stands only as items of a list**, never where the code holds one node, such as
  an assignment's value, where it would take whatever follows it there too.  So `$t = $v...` is
  refused rather than matching `t = u = 1` with `$v...` as `u = 1`.
- **A comparison's operands are a list, and a sum's are not**, because Python's syntax holds
  `x < y == z` as one comparison and `x + y + z` as one sum inside another.  So `$a < $b...`
  matches `x < y == z`, taking `==` into `$b...`, and `$a + $b...` is refused.
- **Two sequences may not stand together in any list** - statements, arguments, elements,
  parameters - since nothing says how many items each takes: `f($a..., $b...)` is refused, and
  `f($a..., x, $b...)` is fine.  An item found by its name divides nothing, so
  `f($a..., k=$v, $b...)` is refused too: `f($..., k=$v)` finds `k` in any place.
- **Where the code repeats a name, an item found by that name may meet any of the items with
  it**, though Python refuses to run such code: `f(a=2, $x)` matches `f(a=1, a=2)`.  Every item
  is still spelt, so `f(a=2)` does not.  The ways of meeting the repeats multiply, so such code
  costs more to search than any other.
- **A name used twice compares items found by their names in any order** inside what it holds, so
  `g($x, $x)` matches `g(f(a=1, b=2), f(b=2, a=1))`.  **A sequence used twice compares its own
  items in the order written**, so `f($s...) + g($s...)` does not match
  `f(a=1, b=2) + g(b=2, a=1)`: comparing a sequence in any order would make some searches grow
  with the cube of the code's length.
- **A search may depend on at most two places at once where it can go more than one way** - where a
  sequence stops, or where a run of statements starts.  Matching patterns with names used more than
  once is, in general, a problem no algorithm solves quickly, so the pattern is refused where its
  search could grow faster than the square of a block's or list's length, rather than accepted and
  left to run for minutes on a long file.  A sequence named twice is fine; two sequences each named
  twice are fine inside a node, which starts where it stands, but not in a run of statements, which
  could start anywhere.
- **Structural patterns ignore files without structural support rather than falling back to
  text**, and say so.
- **A file with structural support that quaff cannot parse stops a structural search** (exit 9),
  including one its language refuses to read, and a Python file in an encoding Python reads and
  quaff does not, such as GBK.
  A textual query alone still searches a file quaff cannot parse.  No search reads a file its
  language refuses to read: a note names it.  A textual query in the same run as a structural
  pattern is stopped with the structural search.
- **A Python file with no coding line is UTF-8 to a structural search, whatever `.editorconfig`
  or git attributes say**, since that is how Python reads it.  A textual search follows those
  declarations, as listed under [Encodings](#encodings), so with `charset = latin1` for `*.py`,
  `find "café"` misses a UTF-8 `café` that a structural search reads correctly.
