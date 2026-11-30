# Principles for the language and its behaviour

**Read this before changing what a pattern means, what a capture is, what an edit may do, or
what quaff says about any of them.**  These principles keep each such decision consistent with
the last.  A case they do not settle is a gap here, closed here first, in the same pull request.

## How to use them

1. **They are in order.**  Where two conflict, the earlier wins.
2. **A decision cites the principle that settles it**, in the commit, the pull request or the
   tracker.
3. **An exception is written down as one**, under the principle it breaks: what it is, what
   forced it, and what would let it be withdrawn.
4. **A principle that no longer fits is changed here**, in a pull request, before code departs
   from it.

## The promise

**quaff makes the edit you described, exactly, or it makes no edit and says why.**

## Safety of the edit

**1. An edit means what it says, or it is not made.**  What is written must mean what the
template means, with each capture standing in it as the unit it was captured as.  Where quaff
can make that true - laying a block out as a block - it does; where it cannot be sure, it refuses,
exit 9, saying how to fix the template.  Exit 0 means the tree is right: a note never stands in
for a refusal.

**2. What the pattern did not mention, the edit does not touch.**  Comments, layout, blank lines,
brackets, trailing commas, line endings, and anything the pattern was silent about (8) pass
through unchanged, or the edit is refused: a comment no capture writes back refuses it.  A wider
diff is not accepted because a formatter would undo it.

**3. An edit reaches wherever its search reaches.**  There is no confinement and no switch for
one: an edit is made wherever its search found the match, through symbolic links included.
Files are written in place, a file whose write fails is put back, and every count is judged
before anything is written, so a failed assertion leaves every file untouched.

## Honesty

**4. Nothing is silent, and nothing is noise.**  Every effect that shaped the result is said, by
the statement that caused it, and what could not have shaped it is not: a note is printed only
where it bears on a count or an outcome.  A file a
structural statement needs and cannot parse refuses the run, exit 9, rather than being skipped.

**5. Refuse rather than guess, and teach the fix.**  A refusal says how to fix the script, and
what it quotes can be pasted back: operands as quaff writes them, never with backslashes.  A
mistyped pattern gets the error its text earns, not one about what quaff did to it.

## Meaning

**6. One meaning for each spelling, and one spelling for each meaning, wherever it appears.**
The same mark means the same thing in a pattern, a rewrite, a text operand and a glob, across
statements and both sides of an edit, or it is a different mark.

- *Exceptions:* `$name` inside a string is literal in a pattern and interpolated in a rewrite,
  forced by measuring the mirrored rule over real edits.  Structural deletion has two spellings,
  `delete` and a replace with an empty template, kept as one operation.  `expect 0` and
  `expect none` are both kept: 0 agrees with the other numbers, none with `any`.

**7. A capture is code, and the same thing everywhere it is used.**  What a hole binds, what
`where` tests and what a rewrite writes - into code or into a string - are one piece of code,
compared as code, with layout taking no part.  Any other view of it is asked for by name.  A hole
binds the node a reader of the pattern would point at, not wider syntax the parser wraps there.

- *Exceptions:* a bound string literal compares by its content and is written as its source, so
  that comparing does not tie a script to one language's quoting.  A sequence used twice compares
  its own items in the order written, though inside a node the order of items found by their
  names takes no part (8): runs are compared in constant time by hashes in source order, and
  reading one in key order breaks the cost check's square bound.  Withdrawn if runs can be
  compared in constant time whatever the order of such items.

**8. A pattern constrains what it spells, and nothing else.**  What a pattern is silent about -
comments, layout, redundant brackets, quote style, and the order of things whose order the
language gives no meaning - takes no part; to constrain it, spell it.  A literal is compared as
written, not as the language would evaluate it: escapes as written, a number by its spelling.
Which parts of each construct may go unspelt is a fact the front end supplies (11).

- *Settled:* keyword arguments are found by their names in any order; a dict's entries keep their
  order, since Python keeps it; an item found by its name divides nothing, so two sequences with
  only such items between them stand together.
- *Settled:* what divides a list's items into runs without being one, such as Python's `/` among
  parameters, is taken by a sequence at its edge as well as between its items, so a sequence that
  does not spell it still reaches the items beyond it.

## Reach

**9. Anything a hole can bind, a pattern can spell.**  Where the language's parser would reject
a pattern a reader understands - a hole after a keyword argument, a hole for dict entries - the
front end makes room for it.  An engine limit, such as
the cost check's, is not the grammar: it is refused under 5.

**10. An everyday question takes one statement.**  If an ordinary question needs several
statements listing syntactic variants, the language is missing something, and that is what gets
designed.  A hole always matches something, so a pattern that silently captures nothing cannot
hide a mistake; one that may match nothing must say so in its spelling.

## Method

**11. Rules over classes, never cases; the engine knows no language.**  The first special case
may be built; the second of its kind waits for the rule.  What is true of one language only is a
fact its front end supplies, and the engine asks for it by role.

- *Exception:* Python's dict entry is a node of quaff's own, `DictItem`, though a kind is
  otherwise the parser's name: Ruff has no node for it, and without one a dict's entries would
  need cases of their own in the engine.  A parser that gives an entry a node needs none.

**12. Decide against real jobs.**  A proposal is run against real jobs before it is adopted.  One
that makes a job take more statements, or lets any job write wrong code, is rejected.  Every
refusal has a test that it refuses, and every rewrite rule a test that it preserves meaning.

## Answers

**13. An empty answer is an answer.**  Exit 1: the run worked and found nothing.  Exit 7: a path
named nothing.  Exit 2: a count the script asserted does not hold.

## Kept from before

- An operation that acts carries an assertion; zero is never implicit.
- No option weakens a check; an override lives on the statement it covers, is named for its
  consequence, and is reported when used.
- The command set only grows; what this build lacks is refused, never parsed and ignored.
- Nothing inside an operand is escaped; markers sit outside the delimiters.
- **The script language is the same for every target language.**  Only the code in a backticked
  pattern or rewrite is in the target's syntax; the holes in it are quaff's, spelt the same
  whatever the target language, their names included.
- The command line is a shorthand for the language, not a second language.
- Degrade in capability, never in honesty; never fall back silently from structure to text.
- The same command gives the same answer on every machine.
- Design broadly, build in steps; add a dependency only when it earns its place.
