# Performance

How quaff's cost is held: budgets on the work the shipped build does, benchmarks on the Python
front end and the matcher, and profiling to find where the time goes.

## Profiling

When a gate flags a regression, a flamegraph shows where the time goes.  The `profiling` Cargo
profile is the shipped `dist` build with full debug information, so every frame is named.

```bash
scripts/install-tools flamegraph    # once
cargo flamegraph --profile profiling --bin quaff -o target/flamegraph.svg \
    -- 'def ' target/corpus/cpython/Lib/test > target/flamegraph.out
```

- **On Linux** it needs `perf` (`linux-perf`), and `--root` where `perf_event_paranoid` refuses an
  unprivileged user; in a container, `--privileged`.  **On macOS** it needs Xcode; if `xctrace`
  fails with *"Failed stoping ktrace session"*, repeat the run.
- **To profile the package's own build** (musl, mimalloc), add `--target` with the package's
  triple and leave out `--bin quaff`, which `cargo flamegraph` refuses alongside `--target`.
- **Send standard output to a file**, as a user's pipe would; the terminal's speed is not quaff's.
- **An `[unknown]` frame inside quaff's code** means debug information is missing: check the
  profile.
- **Clean up** `perf.data` and `perf.data.old` (root-owned under `--root`), or
  `cargo-flamegraph.trace` on macOS after a failed run; `.gitignore` covers all three.

## The budgets

The **Budgets** job in `premerge.yaml` runs `scripts/budgets` on every pull request: the work the
shipped build does over the synthetic corpus, against the limits in `budgets.toml`.  How it
measures, the scenarios, their `-j 4` and scratch paths, and the margins are in the script's
header and comments; what each budget means is in `budgets.toml`'s header.

- **Nothing is timed**: hosted runners vary in speed, so a time budget fails on noise.  Each
  budget counts something the runner's speed cannot move.
- **A budget exceeded is reported, not failed**, because otherwise a feature that moves a budget
  would need a round of CI to set the new limit before the change could be judged.  The job
  warns, and its summary names the budget and the *Limit to set*.  Anything that could not be
  measured still fails.  Making an exceeded budget fail the job again is the owner's decision.
- **The file counts and threads are exact**, since a change in any is a change in behaviour.  No
  path in the project may be opened to read twice, or to write more than twice (an edit opens a
  file once to check it can be written, once to write it), and nothing outside it but what
  `[outside]` allows, each with its reason.
- **The thread count is decided by the files and `-j`, never by the machine**, so a moved count
  means the rule for searching files at once chose differently.  Rule it out first when
  instructions or memory move on a scenario that searches on threads.  A run with no `-j`, which
  asks the system for the core count, is held by the tests, not the budgets.
- **Every run's traces are kept** in the job's `budgets` artefact: what a reviewer reads to judge
  whether a moved budget is still correct behaviour.
- **The guard has a negative test on every run**: the job fails unless `scripts/budgets` fails on
  each broken copy `scripts/break-budgets` builds, naming the budget that guards it.

**Accepted limitations:**

- A pull request that exceeds a budget can merge without setting the limit.  Every later pull
  request then warns about a move it did not make, until one sets the limit by the checklist
  below; its summary's *Limit to set* is still right for that.
- A scenario that searches files on threads varies from run to run by more than its margin
  allows, most likely because which thread takes which file, and so how each thread's heap grows,
  differs; that is not confirmed.  A pull request can be reported over a limit it did not move,
  so read the judged run's spread in the summary before reading a change into it.

Locally it needs amd64 Linux with Valgrind, strace, GNU time and the musl target; elsewhere, a
container of the job's image:

```bash
docker run --rm -it --ulimit nofile=1024:1024 \
  -v "$PWD":/src -w /src ubuntu:<the runs-on release> bash
# inside: apt-get update && apt-get install -y valgrind strace time musl-tools curl build-essential
#         python3 git, then rustup with the musl target, then:
cargo build --locked --profile profiling --target x86_64-unknown-linux-musl --bin quaff
scripts/budgets target/x86_64-unknown-linux-musl/profiling/quaff --repeat 3
```

### Checklist: adding a scenario

1. Add it to `SCENARIOS` in `scripts/budgets`, with the project it runs in, its arguments and
   the exit a correct run gives, and say what it measures in the comment above.  An edit runs on
   a fresh copy each time, so give it `"fresh": True`.
2. Add its table to `budgets.toml` with every budget, provisionally: the job refuses to measure a
   scenario with no table, and reports nothing to set the limits from.
3. Push, and set each limit to the job summary's *Limit to set*, saying in the pull request
   description what was measured and why it is what the scenario should cost.

### Checklist: changing a limit

A limit changes only in the pull request that moves it, and only once the new behaviour is
agreed to be correct.

1. Read the job's summary, and download the `budgets` artefact.
2. Compare the trace with main's latest artefact: `callgrind_annotate` the judged runs' profiles
   for instructions, or diff the `.files.txt` lists for files.
3. Decide whether that is what the change should do.  If not, fix the code, not the limit.
4. If it is, set the limit in `budgets.toml` to the summary's *Limit to set*.
5. Say in the pull request description which budget moved, by how much, and why.

## The benchmarks

The benchmarks hold the Python front end and the matcher, the parts most likely to grow, closer
than the budgets.  `.github/workflows/benchmarks.yaml` counts instructions in
`crates/python/benches/front_end.rs` with gungraun under Callgrind, on amd64 and arm64, against
main counted in the same job.  The workflow's header says how and why; `scripts/benchmark-gate`
holds the rules and its refusals.

- **Synthetic corpus only.**  The rewrite engine itself is in the `quaff` binary, so the budgets'
  editing scenarios count it.
- **A rise is an alert, not a gate**: the job passes and the reviewer judges it.  Changing
  `RULE_PERCENT`, or making a rise fail the job, is the owner's decision.
- **The arena's budget fails the job**, so that a slower arena cannot hide inside a faster parse.
- **The `benchmarks` profile has no debug information**, line tables included: with any, some
  counts on arm64 collapse to a fraction of the work.  `LEAST_COUNT` in `scripts/benchmark-gate`
  refuses such a count.
- **A gate that could not compare has not passed**, and fails the job as not evaluated.
- **Whether the jobs are required checks** is in `workspace.md`.
- **The gate has a negative test on every run**, on amd64: the job fails unless the matcher
  slowed by `scripts/break-benchmarks` raises an alert and passes, and the arena slowed fails the
  budget.

Locally they need Linux with Valgrind and gungraun's runner at the pinned version; elsewhere:

```bash
docker run --rm -it --security-opt seccomp=unconfined --ulimit nofile=1024:1024 \
  -v "$PWD":/src -w /src rust:<rust-toolchain.toml's channel> bash
# inside: apt-get update && apt-get install -y valgrind git, then:
scripts/install-tools gungraun-runner
git worktree add --detach /tmp/main origin/main
scripts/benchmarks /tmp/main "$(mktemp -d)/main"        # note the two directories printed
scripts/benchmarks /src "$(mktemp -d)/pull-request"
scripts/benchmark-gate --main <main's directory> --pull-request <the pull request's directory>
```

`seccomp=unconfined` lets gungraun turn off address-space randomisation.  A local count compares
only with another made in the same container.

### Checklist: adding a benchmark

1. Add a `#[bench::<id>(...)]` case or a new `#[library_benchmark]` function in
   `crates/python/benches/front_end.rs`, with everything not being counted in its setup call.  A
   comment above a benchmark is `//`: gungraun refuses a doc comment.
2. Use only the synthetic corpus, through the tests' `common` module.
3. Run it locally, and check with `callgrind_annotate` that its count is the work it names.
4. A new or renamed benchmark is compared with nothing on its own pull request; say so in the
   description when renaming.

### Checklist: an alert or a blown budget

1. Read the job summary, and download the `benchmarks-<arch>` artefact.
2. `callgrind_annotate` the benchmark's profile on both sides and compare.
3. Decide whether that is what the change should cost.  If not, fix the code.
4. If it is, say in the pull request description which benchmark rose, by how much, and why.
5. For the arena, once the owner agrees the new cost, change `ARENA_BUDGET_PERCENT` in the same
   pull request, with the reason in the commit, and with it the figure and fixtures in
   `crates/quaffed/tests/benchmark_gate.rs`, and the slowed adapter in
   `scripts/break-benchmarks`, which must still exceed the new budget.
6. Changing `RULE_PERCENT`, or making a rise fail the job, is the owner's decision.

## Recording to InfluxDB

After each merge to main, the budgets and the benchmarks are posted to InfluxDB so their trend
can be followed; nothing gates on what is recorded.  `scripts/record-measurements` and the
comments in `record-measurements.yaml` and `catch-up-measurements.yaml` say how posting, keeping
and catching up work.

- **The measuring jobs write the points** (`scripts/record-measurements budgets` and
  `benchmarks`), because only they know the runner they measured on.  They write them on pull
  requests too, so a change that breaks them fails before it merges.
- **Only `record-measurements.yaml` and `catch-up-measurements.yaml` get the InfluxDB secrets**,
  and both skip anything but a push to main in this repository, a fork's run included.  No
  merge's measuring run is cancelled by a later one, so every merge is measured.
- **What is recorded**: `quaffed_budget`, one point per scenario, and `quaffed_benchmark`, one
  per benchmark and architecture with Callgrind's counts under Callgrind's own names.  Tags are
  what a dashboard groups by - `scenario`, or `benchmark` and `function`, then `arch`, `os` and
  `runner_image` - and the commit is a field, so the series do not multiply with every commit.  A
  new figure is a new field and a new architecture a new tag value, so neither changes what is
  already there.
- **Nothing measured is lost to a failed post**: what could not be posted is kept as the
  `unrecorded-measurements` artefact and posted by a later run or the daily catch-up; what
  InfluxDB refuses as malformed is kept as `rejected-measurements` and never posted again.  Only
  an artefact a Record measurements run left is posted, since any pull request's run can upload
  one of that name.  Posting twice is safe.
- **The catch-up is a workflow of its own** because GitHub disables a scheduled workflow after a
  spell without activity; every merge's run re-enables each scheduled workflow its enable step
  names.
- **A failed run is posted to Slack**, and its job summary says how to post by hand.

### Checklist: recording a new figure

1. Add it to `BUDGET_FIELDS` or `BENCHMARK_FIELDS` in `scripts/record-measurements`, under the
   name a dashboard should see; a new budget figure also needs `scripts/budgets --json` to write
   it.
2. Add it to the expected points in `crates/quaffed/tests/record_measurements.rs`.
