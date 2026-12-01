# Textual search

How `quaff` searches, textually and structurally, and why it is built that way, with the command
line and the exit codes.  The script language is `script.md`; what a user sees, with examples, is
`docs/language.md`, which this page does not restate.  Further kinds of search join this page.

## The command line

The forms, options and their refusals are `docs/language.md`, _Running quaff_.  The parser is
`src/cli.rs`:

- **Parsing is hand-written**, not built on an argument library: the order of sources matters,
  and a library's usage errors exit 2, which here means an assertion failed.
- **Sources compose in command-line order** into one program.  `-s TEXT` is `find` of that text
  exactly, and `-p PATTERN` is `find` of a backticked operand.  `-f -` may be given once.
- **A script is UTF-8.**  A leading byte-order mark on a file or standard input is skipped, as in
  a searched file (`src/run/sources.rs`); anywhere else it is content inside an operand and an
  error outside one.
- **An output other than `-o text` exits 5, not 3**, as a construct this build does not have,
  since a later build may have it.
- **The help (`src/help.rs`) must be enough on its own** for an agent that has never seen
  `quaff`: every invocation form and every statement has a `$ quaff` example.
  `tests/help_examples.rs` runs each and requires exit 0, and lists the forms and statements that
  must have one; a form or statement this build gains joins that list and gets an example in the
  same change.

## A run's phases

A run (`src/run.rs`) is a pipeline of phases, each a module under `src/run/` with one entry
point, whose doc comment says what it takes and gives.  **A statement kind is added by extending
these types**, not by threading a new value from one end of the run to the other.

| Phase | Module | Gives |
|---|---|---|
| Reading | `sources.rs` | `Built`: the program, checked, and each source's text |
| Planning | `plan.rs`, `compile.rs` | `Plan`: the steps, the patterns in order, each compiled for each language |
| Scoping | `scoping.rs` | `Files`: the files found, each with the patterns that look at it |
| Execution | `execute.rs`, `parallel.rs` | `Searched`: every match, and every edit held, not written |
| Evaluation | `evaluate.rs` | the results printed, the edits written, and `Evaluated` |
| Reporting | `report.rs` | the notes, on standard error |

Every failure a phase can end a run with, and its wording, is in `failure.rs`.  The order is what
keeps a run's promises, and a change must keep both:

- **Every pattern and `where` is compiled before discovery looks at a file**, so a script error
  is one however large the tree.
- **Nothing is printed or written until evaluation has decided the outcome**, so a run that fails
  prints nothing.

**What a run knows about each pattern is one record per phase** - planning's `Searching`,
execution's `Found` - never lists matched up by index.  A pattern's index is its place among the
run's patterns in program order, the same in both.

### The unit of work

**Execution's unit of work is a file**: read once, and taken only through its own patterns (those
whose scope holds it), in batches (`Batch` in `src/run/execute.rs`).  Each file gives a `Searched`
of its own, gathered into the run's in discovery order.  **Nothing a file's search does may
depend on another file's**, so files can be worked on in any order and the order of the results
depends on discovery alone.

**A statement that works across files does not fit this unit**: one that follows references into
other files, or binds a set a later statement ranges over, needs what other files gave, and a
file's search has nothing but the file.

### Sharing work between threads

Files are searched on threads of the run's own: `at_once` and `cost` in `src/run/execute.rs`
decide how many, and `in_order` in `src/run/parallel.rs` runs them and gathers in order.  Their
doc comments give the mechanism.  The decisions:

- **The number of threads follows from the files and the limit alone**, so with `-j` it is the
  same on every machine.  Not from the machine's load, because that would make it depend on the
  moment, and a load average is too stale to say anything about a run that lasts under a second.
- **The machine is asked how many it runs only once the work is worth more than one thread**, so
  a small run never reads a container's CPU quota.
- **Results are gathered strictly in discovery order**, and the first failure in that order ends
  the run, as it would one file at a time.
- **Fewer threads than asked for is a note, not a failure**: a container's limit on processes must
  not stop a search that could be answered more slowly.

**What the threads share is read-only, or locked for one question at a time.**

- The plan and its compiled patterns are only read.
- The store in `src/contents.rs` reads a kept file with its lock held, so every other read waits:
  only a file read for what it says about other files, or before the search, may be named to
  keep, never one read only to be searched.
- Each project's encoding declarations (`src/workspace/git.rs`, `src/editorconfig.rs`) have one
  lock per project, held for the whole question; the comments there say why not one per file.

**Nothing a thread does decides the order of the output.**  Matches, counts and notes come from
the gathered results.  A note that comes from state the threads share must be gathered in
discovery order too, as the declaring files with unusable lines are (`Searched::skipped`), or it
will come out in a different order from run to run.

## Discovery

What is searched, as a user sees it, is `docs/language.md`, _What is searched_.  How it is built:

1. **The project root comes from the workspace** (`src/workspace.rs`), the only part of quaff that
   knows any version control system.  For git, `.git` is tested for existence rather than type,
   so a submodule's `.git` file counts.  With no root, the current directory stands in.
2. **Discovery starts from a base**: the command-line scope, or for a statement with an `in` and
   none, the directory its glob's leading text names, or the current directory.  Each distinct
   base is walked once, by the rules of the project it is in (`Projects` in
   `src/run/scoping.rs`), and each project keeps its own declarations.
3. **quaff walks the project itself** (`src/discover.rs`), with the `ignore` crate's pattern
   matcher but not its walker, because no ignore file above the project root may be read, and a
   directory is listed only once it is to be entered, so an ignored `node_modules/` costs
   nothing.  `an_ignored_directory_and_one_beside_the_scope_are_never_listed` holds the second.
4. **Ignore files rank as the `ignore` crate's walker ranks them, and a repository's own apply
   only within it**, as git's do (`Rules::ignored_in`).  With no project the walk is still given
   git's ignore files (`workspace::ignore_files_outside`), so a repository it enters keeps its own
   rules and declared encodings (`Projects::of_file`).
5. **Which files are listed is held to git's own answer** by
   `discovery_agrees_with_git_on_which_files_it_lists`, which replays what
   `scripts/generate-ignore-cases` recorded.  To pin a behaviour, add a case there and run it
   again.
6. **The walk starts at the boundary and narrows to the base** (`walk`), so the ignore files
   between them still apply, and naming an ignored path crosses only the boundaries on the way.
7. **Every file is read once, through `src/contents.rs`**, whatever reads it, since an ignore
   file, `.gitattributes`, `.editorconfig` or a `-f` script may also be searched.
   `tests/contents_containment.rs` fails if any other source file of the binary reads a file
   itself.  Ignore files are parsed from those bytes (`parse_ignore_file`), held to the crate's
   own parsing by `ignore_files_are_parsed_from_their_bytes_as_the_ignore_crate_parses_them`.
8. **No git configuration is read**, so no global excludes file.  Links, special files, bad
   ignore lines, unreadable paths (exit 7, never a short answer) and path order are as
   `docs/language.md` says.

## Scope and filters

Which files each statement looks at (`src/scope.rs`, `src/run/scoping.rs`).  The path rules are
`docs/language.md`, _Paths and globs_, and the module doc of `scope.rs`.

- **Every pattern of the run has its own scope**: its base, its `in`, and the part of its `where`
  a path alone can decide.  A file no pattern looks at is not read.
- **A glob's leading directory is resolved on disk** (`scope::on_disk`), so it names what a path
  with no wildcard would and follows a symbolic link as discovery does; `contains` is text in the
  path as printed.  A path with no wildcard is compared by where it is, not as text.
- **A glob is matched by segments** (`src/glob.rs`): what a segment is - a path's directory name, a
  string's line - is the engine's to decide.  Globs compile to `regex-automata`, so no glob can
  make a match slow.
- **The units rule: a unit a statement does not need is never parsed for it**, so it cannot refuse
  the run, exit 9.  `where` is decided as far as it can be before a file is parsed (`FileTest`),
  every test of a metavariable unknown; a file whose `where` is false whatever the unknowns are is
  not needed.  So excluding by `FILE` and by `in` behave alike.  For structural search the unit is
  a whole file.
- **A test of a metavariable is decided per match** (`src/filter.rs` says how).  The pattern with
  its tested names must not be too costly (`Pattern::costly_with`, checked in
  `src/run/compile.rs`), and one that would be is refused before any file is read.
- **The command-line scope narrows every statement**, and an `in` finds the same files whether or
  not a scope holding it is given: the deeper of the two is walked, and an `in` sharing nothing
  with the scope looks at nothing.  A note says so only where the scope changes what the statement
  looks at.
- **A path is computed only where something reads it**: with no `in` and no `where` no file's
  path is worked out as a glob would see it.
- **What names nothing is said**: an `in` naming nothing fails the run, exit 7, and a `FILE
  matches` path that is not there is noted, each with the marker spelling of a path that reads as
  a glob (`scope::as_markers`).

## Matching, in the file's own encoding

**A query is matched by encoding it as the file is encoded, never by decoding the file**
(`crates/encoding`, `src/search.rs`).  `src/resolve.rs` decides the encoding as `encoding.md`
describes, which settles how the file is searched:

| the file is | a query is matched |
|---|---|
| binary (`resolve.rs`) | not at all; counted |
| in a known encoding | as its bytes in that encoding, on character boundaries (`search::search`) |
| of unknown encoding, or declared in one quaff does not read | an ASCII query by its bytes, as a **possible match**; a non-ASCII query not at all, with a note |
| refused by its language's own reader, as a Python file `CPython` refuses | not at all, with a note |

**A possible match is never counted, and its file is never edited**: ASCII bytes are the same in
every ASCII-compatible encoding, but in some encodings they can end a character.  A file declared
UTF-16 or UTF-32 by a name quaff does not read is not searched at all.

**A file is read whole**, so a search needs about the size of the largest files being searched at
once.  No size limit is applied.

## Structural search

A structural pattern is matched by shape against files in a language quaff parses, through the
syntax arena and that language's front end (`syntax.md`, and `python.md` for Python).  User
behaviour is `docs/language.md`, _Which files_.  The rules (`src/structural.rs`, and the file
loop in `src/run/execute.rs`):

- **Each file's language is identified by its name alone** (`languages::LANGUAGES`), and the
  pattern applied as that language reads it.  The file is decoded as the language's own reader
  decodes it; a declaration that gives the textual tier another encoding does not change the text
  the parser is given, since it does not change what the language runs.
- **A file that cannot hold a match is not applicable, never an error**: one in no language quaff
  parses, or in one that cannot read the pattern.  It is never matched as text instead, and is
  counted in a note.
- **A file with structural support that quaff cannot parse refuses the whole run**, exit 9,
  because a count that skipped it could not be trusted; this follows the units rule.  A run with
  no structural pattern still searches such a file as text.
- **A pattern is compiled before any file is read, once for every language quaff parses**, with
  its rewrite and its `where` (`src/run/compile.rs` says which failures are script errors and
  which refuse an edit).  An error is placed in its source's terms, as `-p, at character 6` or a
  script's line and column, never as a byte offset into the pattern.

## Output

The format is `docs/language.md`, _Output_; the rendering is `src/output.rs`.  The rules behind
it:

- **Columns count characters in the file's encoding**, a byte that does not decode counting as
  one, for textual and structural matches alike.
- **Anything not looked at, or looked at without certainty, is said** in a note, never silently
  left out.  The locale may prompt a hint but never decides anything (`execute::locale`).
- **A failed assertion goes to standard error before the notes**, with where it was written, the
  counts expected and found, and any files its query could not be searched in.
- **A closed standard output stops the printing, not the run**: assertions are still evaluated,
  so the exit code is still the answer.
- **A match holds where its code is, never the code** (`Hit`, `Code` and `Held` in
  `src/run/execute.rs`), because every match is held until the run prints and overlapping
  structural matches would otherwise hold about the square of a block's length.  `Hit` is `Copy`,
  so a field that owns memory does not compile.  Of each file a structural match was found in, the
  run holds the smaller of the file and the code its matches cover.

## Exit codes

The table a user meets is `docs/language.md`, _Exit codes_.  What each code means, for choosing
one for a new failure:

| code | means |
|---|---|
| 0 | every assertion held; or, with no assertion, something was found |
| 1 | nothing was found and there was no assertion; not an error |
| 2 | an assertion failed |
| 3 | the command line or script is wrong: usage, a malformed script, an empty program, an edit with no `expect` |
| 5 | a statement or construct this build does not have, which a later build may |
| 6 | a file to be edited changed, or went, after it was read; nothing is written |
| 7 | an I/O error, naming the path and quoting the system's error; an `in` naming nothing |
| 9 | the script or a file must change first: an unparseable file a structural search needs, or an edit that cannot be made as written |

- **An assertion block** - consecutive `find ... expect` statements - is evaluated to the end, and
  the run stops after it if any failed, exit 2.
- **An assertion is decided by hits alone**, so that a file quaff cannot read never blocks an
  answer about those it can, and a `find` and an edit with the same `expect` count the same
  matches.
- **A run that cannot give an answer - exit 3, 5, 6, 7 or 9 - prints nothing on standard
  output.**  Every message says what was being done, quotes the path or argument, and says what
  to do where there is something to do (`src/run/failure.rs`).

## Editing

`replace string` edits text (`src/run/execute.rs`, `src/search.rs`, `src/write.rs`), and a
structural `replace` edits code (`src/rewrite.rs`), through the same pipeline.  `delete` is a
structural `replace` whose rewrite is empty.  What an edit does, as a user sees it, is
`docs/language.md`, _Replacing text_, _Replacing code_ and _Deleting code_.

### Holding and deciding

- **Each file is read once and taken through the program's statements in order**, in batches; a
  replace changes it for the statements after.  Its encoding is decided once, from disk.
- **Edits are held in memory to the end of the run as splices** (`src/changes.rs`), never a whole
  copy per edit.  The whole file after a replace exists only while the run is on that file; the
  parse check, the writer and printing rebuild each version one file at a time.  Each replace
  reports what it wrote over - a textual one its matches, a structural one its outermost matches -
  and `Changes::between` checks the rest.
- **The outcome is decided before anything is printed or written**, in this order: a silent first
  pass decides each count, and for a replace whose count holds, whether the encoding can write it
  and whether a structural replace can be made as written; then every changed file with
  structural support that parsed must still parse; then the files are written, unless
  `--dry-run`; then the results are printed.  So a count that does not hold is told first, exit 2,
  and a run refused with exit 6, 7 or 9 prints and writes nothing.  Only an unparseable file with
  structural support refuses before any count.
- **Only a file of known encoding is edited** (`search::replace`), so a replace counts what the
  same `find` counts.
- **A file an earlier replace broke is refused as an edit** when a later structural statement
  needs it, naming the replaces that changed it, not as a file that cannot be parsed, since on
  disk it parses.

### Writing

- **Files are written in place, never by renaming a new file over them** (`src/write.rs` says
  why), all or none, with a failed write put back from the original bytes.
- **Accepted limitation:** a process killed, or a machine losing power, during the writes can
  leave a file half-written.
- **Accepted limitation: nothing is flushed to disk**, while how to make writes durable is
  undecided; `Flush` in `write.rs` is where it goes.
- **`src/write.rs` is the only file besides `src/contents.rs` that opens a project's files**, and
  only to write; `tests/contents_containment.rs` holds both.
- **A file changed since it was read is never written over: optimistic checking, not locking.**
  Every read records the file's identity from the open file before its bytes (`src/identity.rs`);
  before anything is written, `contents::unchanged` trusts an identity that vouches for the file
  and otherwise compares the bytes the run holds, which stands in for a content hash.  Any change,
  or the file gone, refuses the run, exit 6.  Not a lock, so nothing waits on another process and
  nothing is left behind by a crash; **accepted limitation:** a write landing between the check
  and the write is lost.
- **An identity vouches only for what its system can show**: each system has its own `platform`
  module in `identity.rs`, whose doc says what it compares and why a recent timestamp is never
  trusted.

### Structural rewrites

`src/rewrite.rs`'s module doc gives the model: a rewrite is built from the captures and the
template alone, and what neither writes is derived.  The rules a change must keep, each with
where it lives:

- **A structural replace edits a file's decoded text and encodes it back** (`Source::encode`),
  which gives a file's own bytes back exactly, so every byte outside the matches is kept.
- **A capture is widened over brackets that only wrap it** (`whole_brackets`).  A sequence around
  an item found by its key writes its range less what it left out (`Captured::left_out`,
  `held_pieces`).
- **Layout the template does not decide is the file's, by one rule** (`diffed`), applied between
  holes (`Job::gaps`), at the match's ends (`Job::edge_gaps`) and between statements
  (`Job::statement_gap`), and checked to lex as the template's would (`Job::diffed_gap`).
  Stretches are paired by place, not by hole (`Job::positions`): a rewrite that reorders holes
  keeps the file's layout between places, but a comment there, written about the code beside it,
  refuses the edit.
- **Accepted limitation:** a stretch is compared only within `MOST_COMPARED`; a longer one takes
  the template's layout, and may join lines it did not change.
- **Layout and comments at a bracket's edges, and trailing commas, are carried**
  (`src/rewrite/layout.rs`), and a bracket no node owns is put back round the same children
  (`Job::rebracketed`).  A trailing comma carried is one the arena keeps no token for
  (`ignored_by_matcher`), so the matcher and the edit agree on it.
- **What the user did not write is derived, never guessed**: indentation from the indent unit where
  the match stands (`local_unit`) - its own block's step, else the step of the block it stands
  in, else the file's first block's - else the rewrite's, and with none the edit is refused; line
  breaks as the file's own line ending.  The unit is read where the match is because Python lets
  each block indent its own way, and a template written back unchanged must change nothing
  (principle 2).
- **Statements that share a line are given lines of their own where they need them**
  (`src/rewrite/lines.rs`), and `Placed` is the backstop: a statement left in another block than
  the match's refuses the edit.  Every match's layout is decided before any is written.
- **What the pattern ignored must survive, or the edit is refused**, exit 9: a comment no capture
  writes back, unless carried at a bracket's edge, and a trailing comma with no one place to go.
  A block's comments are its statements' or its header's, not left between them: comments on
  lines of their own before a block's first statement widen the capture that starts there
  (`leading_comments`), and move to another depth with those statements (`moved` measures the
  depth from the first line of code), and one on the header's line is carried to the end of the
  line the rewrite writes before that capture (`Header::carry`), since a reader points at each
  with the code it stands beside (principle 7).  The blank lines between a header and its block
  stand where the rewrite writes none there itself (`Header::carry_blank_lines`), as between two
  statement holes, and brackets the template writes round sites that all wrote nothing stay
  where the file wrote them empty, comments aside (`brackets_written_empty`): what the pattern
  did not mention, the edit does not touch (principle 2).
- **Unnamed holes are named** (`name_every_hole`), so a bracket inside what a hole matched is the
  hole's.
- **Matches nested in one another's holes are rewritten in levels** (`nested`); other overlaps are
  refused.
- **A value written into a string is escaped** (`FrontEnd::escaped`) and questioned; one that
  changes the literal's token structure is refused.
- **A capture that is no longer one node once written is refused** (`regrouped`), never
  bracketed, since brackets would write something other than the template.
- **An edit that leaves code outside the construct its language requires is refused**
  (`left_outside`, through `FrontEnd::misplaced`, listed in `python.md`).  Only what the edit
  wrote is judged, beyond as many of the same kind as were outside in what it wrote over.  A text
  search for the keywords skips the extra parse for an edit that writes none of them.
- **Every refusal is decided in the silent first pass**, once its replace's count holds.

### Deletion

**A rewrite with no code deletes** (`deleted`, `Deletion`), and the rules above about what the
pattern ignored do not apply: everything inside a match goes with it, comments included.  What
each match takes is the `deleted` doc comment and `docs/language.md`, _Deleting code_.  The rules:

- **A separator is taken only where the parent node holds it**, as the language's `Editing` names
  separators, so a comma belonging to a neighbouring expression is never taken.
- **A list the language needs a separator after a lone item in** gets one written (`lone_items`).
- **A match that takes nothing is refused unless it is a statement or a droppable item**
  (`Editing::droppable_items`).  That is an allowlist, not a list of the kinds known to go wrong,
  so a position nobody thought of is refused rather than let through.
- **An empty block left behind is the language's parse check to judge.**
- **An empty rewrite is reported as a delete however it is spelled** (`Replacing::deletes`); one
  that is only a comment is a replace.

## Checklist: changing what a search prints or how it exits

1. Change the code, and the unit tests in the module that owns the behaviour.
2. Update the end-to-end snapshot that shows it, reviewing the new `.snap` before accepting it;
   `testing.md` says how.  A new message or exit path gets its own snapshot.
3. Update `docs/language.md`, and this page where the design changes, in the same change.
4. If the dependency graph changed, cover every new crate in `packaging/deb/copyright`, as
   `release.md` says; `crates/quaffed/tests/packaging.rs` fails until it is there.
