# Principles for the language and its behaviour

What a pattern means, what a capture is, and what an edit may do to the code around it were
decided one case at a time, each decision sound where it stood, and together they did not add up:
one capture was three different things depending on where it was used, one character meant four
things, and three kinds of edit wrote wrong code and reported success.  These principles are what
keeps the next decision consistent with the last.  Faced with a new case, the consistent answer
should be the obvious one; a case they do not settle is a gap in this file, closed here once, not
a decision taken for that case alone.

**Read this before changing what a pattern means, what a capture is, what an edit may do, or
what quaff says about any of them.**  This file is where the principles are worded, and it
changes like the code: a principle that no longer fits is changed here, in a pull request, before
the code that departs from it.

## How to use them

1. **They are in order.**  When two pull in different directions, the earlier wins: safety of
   the edit first, then honesty, then meaning, then reach, then method, then answers.
2. **A decision cites the principle that settles it**, in the commit, the pull request or the
   tracker.  If it needs none, it probably was not worth recording.  If none settles it, add or
   amend a principle first, then decide.
3. **An exception is allowed, and is written down as one**: which principle it breaks, the
   evidence that forced it, and what would let it be withdrawn.  The rewrite-side rule for
   `$name` inside a string is the model: it breaks principle 6, and it was forced by a
   measurement, the mirrored rule having left 16 of 24 cases silently wrong.
4. **They are tested like code.**  A proposal is run against real jobs (principle 12) before it
   is adopted.

## The promise

Everything below serves one sentence:

**quaff makes the edit you described, exactly, or it makes no edit and says why.**

## Safety of the edit

**1. An edit means what it says, or it is not made.**  A rewrite is a statement about code, not
about text.  What is written must mean what the template means with the captures standing in it
as the units they were captured as.  Where quaff can make that true - by laying a block out as a
block - it does.  Where it cannot be sure, it refuses: a capture the language would read together
with its surroundings, such as `$a * 2` written over `f(x + 1)`, is refused, exit 9, with advice
to put brackets round the hole.  A statement has three outcomes and no others: done, refused, not
applicable.  A note never stands in for a refusal, and exit 0 means the tree is right.  There are
no exceptions.

- *Why:* the most serious defects found were all one thing, text substituted where code was
  meant: `dbl(a + b)` rewritten by `$a * 2` became `a + b * 2`, and quaff noticed and wrote the
  file anyway, with a note.
- *It rules out:* write-and-warn, in any form; "still parses" as enough of a check wherever more
  can be checked cheaply.

**2. What the pattern did not mention, the edit does not touch.**  Comments, layout, blank lines,
brackets, trailing commas, line endings, and any syntax the pattern was silent about (principle
8) pass through an edit unchanged.  If they cannot, the edit is refused - except that, until
comments are anchored to the code they belong to, a comment is never the reason: one an edit
removes is reported with its file, line and text.  A minimal diff is an invariant, not a goal.

- *Why:* a rewrite reflowed an argument list it had not been asked to change and deleted a
  trailing comment without a word, while a comment inside a match was a refusal: three behaviours
  for one situation.
- *It rules out:* "a formatter will fix it" as a reason to accept a wider diff.

**3. An edit reaches wherever its search reaches, and what a failed run leaves is stated.**
Writing reaches as far as reading, deliberately, outside the project and through a symbolic link
included; there is no confinement, and so no switch to override one.  Files are written in place,
and a file whose write fails is put back.  Every count is judged before anything is written, so a
failed assertion leaves every file untouched.  A run killed between two files can be left
half-applied, an accepted limitation until a run leaves a record the next one can read.

## Honesty

**4. Nothing is silent, and nothing is noise.**  Every effect that shaped the result is said, by
the statement that caused it; what could not have shaped it is not.  A message that appears on
every run is not information.

- *It settles:* an edit that changed nothing says so; anything removed beyond the match is named
  or the edit refused; a note is printed only when it bears on a count or an outcome.  A statement
  may skip what it cannot read, naming it, only where skipping cannot change the outcome: a `find`
  with no `expect` or with `expect any`.  Any other count, and every edit, refuses the run, exit
  9, since a not-applicable assertion is not a passed one.

**5. Refuse rather than guess; and a refusal teaches the fix, in quaff's own notation.**  A
diagnostic that does not tell you how to fix the script has not finished, and what a message
quotes must be something the user can paste back: operands as quaff writes them, never with
backslashes.

## Meaning

**6. One meaning for each spelling, and one spelling for each meaning - wherever the spelling can
appear.**  The same mark means the same thing in a pattern, a rewrite, a text operand and a glob,
across statements and across the two sides of an edit, or it is a different mark.

- *Why:* text against structure was chosen three ways on three statements; a sequence was
  `$a...` in code and `$a` followed by literal dots in a string.
- *The recorded exceptions:* `$name` inside a string is literal in a pattern and interpolated in
  a rewrite, on measurement.  Structural deletion has two spellings, `delete` and a replace with
  an empty template, kept as one operation.  `expect 0` and `expect none` are both kept: 0 is
  consistent with the other numbers, and none with `any`.

**7. A capture is code, and it is the same thing everywhere it is used.**  What a hole binds,
what `where` tests and what a rewrite writes are one piece of code with one identity, compared as
code under one rule, with layout taking no part, as in a pattern.  Any other view of it - the text
between a string's quotes, its source with layout, a name's letters - is asked for by name.  A
hole binds the node a reader of the pattern would point at, not whatever wider syntax the parser
wraps that place in.

- *The recorded exceptions:* a bound string literal has two faces, its content for comparing and
  its source for rewriting, so a quoted `where` test sees what is between the quotes and a rewrite
  writes the literal as it stood: comparing source text would tie a script to one language.  And
  a sequence used twice compares its own items in the order written, though code inside them,
  and a single node, ignores the order of items found by their names (principle 8): runs are
  compared in constant time by hashing them in source order, and reading one in full instead was
  measured to make an accepted search grow with the cube of the code's length, 78,660 then
  4,793,604 steps at four times the length.  It is withdrawn if runs can be compared in constant
  time whatever the order of such items.

**8. A pattern constrains what it spells, and nothing else.**  A pattern that does not mention
comments, layout, redundant brackets or quote style matches whatever is there, and the same holds
for everything a pattern can be silent about: decorators, `async`, annotations, type parameters,
an `else`, an assertion's message, and the order of things whose order the language does not care
about.  To constrain one of them, spell it.  A literal is compared as written, not as the language
would evaluate it: quaff decodes nothing, so a string's escapes are compared as written and a
number by its spelling.

- *It settles:* keyword arguments are found by their names in any order, and code compared as
  code (principle 7) ignores their order too.  A dict's entries keep their order, since the
  language keeps it.  An item found by its name divides nothing, so two sequences with only such
  items between them stand together.  Which parts of each construct a pattern may be silent about
  is a list per language, supplied by its front end (principle 11).

## Reach

**9. Anything a hole can bind, a pattern can spell; and the target language's grammar does not
get to refuse a useful pattern.**  Where the language's own parser would reject a pattern a
reader understands perfectly - a hole after a keyword argument, a hole standing for dict entries,
a keyword argument or an `except` clause on its own - the front end makes room for it, by one
general mechanism rather than a case each.  A limit of the engine, such as the cost check's, is
not the grammar, and is refused under principle 5 with advice.

**10. An everyday question takes one statement.**  If an ordinary question has to be asked as
several statements that list syntactic variants, the language is missing something, and the
missing thing is what gets designed - not a longer script.  A hole that may match nothing says so
in its spelling; one that does not always matches something.

## Method

**11. Rules are written over classes, never over cases; and the engine knows no language.**  A
special case is evidence of a missing rule: the first may be built, and when the second of its
kind appears, the rule is written before the second is built.  Anything true of one language only
- what a statement is, what separates a list, what an empty block needs, what a pattern may be
silent about - is a fact its front end supplies, and the engine asks for it by role.

**12. Decide against real jobs.**  Every proposal about the language is run against real jobs
before it is adopted: examples are run, not imagined.  A change that makes a job take more
statements, or lets any job write wrong code, is rejected, and a job found hard is added.
Verification is aimed where damage is done: every refusal has a test that it refuses, and every
rewrite rule a test that it preserves meaning.

## Answers

**13. An empty answer is an answer, not an error.**  Exit 1 means the run worked and found
nothing.  Exit 7 means something that should have been there was not: a path that names nothing,
or a glob whose leading directory is missing.  A glob that selects nothing is exit 1, since it is
a question about which files there are.  An assertion or an edit whose count does not hold is
exit 2: there the script said what the answer should be.

## Kept from before

- **An operation that acts carries an assertion; zero is never implicit.**
- **No option weakens a check**; an override lives on the statement it covers, named for its
  consequence, and is reported when used.
- **The command set only grows**; what this build lacks is an unknown statement, never parsed and
  ignored.
- **Nothing inside an operand is escaped**; markers sit outside the delimiters.
- **The script language is the same for every target language**; only a backticked pattern is in
  the target's syntax.
- **The command line is a shorthand for the language, not a second language.**
- **Degrade in capability, never in honesty**; never fall back silently from structure to text.
- **The same command gives the same answer on every machine**, and identical inputs give
  byte-identical output.
- **Design broadly, build in steps**; tie quaff to no one tool, and add a dependency only when it
  earns its place.
