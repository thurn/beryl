# Benchmarking

How to measure small optimizations in Vellum without fooling yourself. The
`vellum_bench` crate (`engine/crates/vellum_bench`) holds the support code and a
worked example, `example_*`, that follows every rule here.

The problem: a 2% speedup is smaller than the noise in a wall-clock benchmark on
a machine that is always busy. The development Mac runs many agent sessions and
slow CI at once, and a load average of 20 to 40 on its 18 cores is normal. There
is no quiet machine to wait for, so every measurement here is made under that
load. We measure two ways, and believe a result only when they agree.

## The strategy

1. **Make the benchmark deterministic.** Same inputs, same work, every run.
2. **Count instructions** with Gungraun in a Linux VM (`just bench-count`).
   Exact, identical on every run, unaffected by load. The first and fastest
   answer.
3. **Confirm with interleaved timing** on macOS or Windows, under the machine's
   normal load (`just bench`): old and new in one executable, timed in A B B A
   order, with the median ratio and its confidence interval as the spread. This
   catches what counts miss: cache misses, branch mispredictions, the real
   allocator.
4. **Track absolute times** with Criterion and saved baselines, for regressions
   over time.

| Tool                   | Measures                  | Noise              | Use it for                |
| ---------------------- | ------------------------- | ------------------ | ------------------------- |
| Gungraun (`*_counts`)  | instructions, cache model | none               | every change, first       |
| ABBA (`*_abba`)        | wall-clock ratio B/A      | cancels drift      | is new faster than old?   |
| Criterion (`*_timing`) | wall-clock per call       | drift between runs | absolute times, baselines |

## Commands

```bash
just bench-count
```

```bash
just bench -p vellum_bench --bench example_abba
```

```bash
just bench -p vellum_bench --bench example_timing
```

- `just bench-count [cargo bench flags]` runs the Gungraun benchmarks (default
  `--bench '*_counts'`) in `vellum-bench` under Lima on macOS or WSL on Windows,
  creating the Linux environment on first use, or on a Linux host itself. The
  benchmarks are built as static musl binaries for the host architecture
  (`x86_64-unknown-linux-musl` or `aarch64-unknown-linux-musl`) with Rust's
  self-contained linking and no `target-cpu`, so no host C library or C compiler
  takes part in them and a build from one x86-64 machine runs and counts the
  same on another. `just bench --counts` runs the same command.
  `just bench-count` and `just bench` build `-p vellum_bench` unless the flags
  name a package: from the whole workspace, Cargo would build in the features
  other members' tests turn on, such as `coverage`, which no app or search build
  has.

- `just bench [--force] [cargo bench flags] [-- harness flags]` builds, checks
  that the CPU is not slowed (battery, Low Power Mode, throttling), then times
  and logs the load before and after. `-- --quick` gives the ABBA harness 30
  rounds instead of 300; Criterion takes its own flags, such as
  `-- --save-baseline before`. It builds under the `search` profile unless the
  flags name a `--profile`. The default CPU is `apple-m4` on ARM64 Macs and
  `native` on Windows x86-64.

- `just count-gate` counts the `decide` and `dandan` groups of `lucca_counts` in
  the VM, once built, and fails when the `decide` sum runs more than the
  tolerance above the verifier's bar in
  `engine/crates/vellum_bench/count-gate.toml`. It prints each deck's
  instructions per step and the Dandân count
  ([The champion decision benchmark](#the-champion-decision-benchmark)). Compare
  counts taken on the same verifier with the same calibration. Ignite keeps a
  separate trend for each calibration. The file's comments say when a bar may
  rise. Ignite runs the check as `counts:champion` on macOS and Linux, including
  in a cloud worker's landing gate.

- A profile can list sharers, `[profile.<verifier>.sharers.<name>]`:
  environments that count exactly what that verifier counts and so judge against
  its limits. The count benchmarks are static musl binaries, and each cloud
  sharer pins its distribution's Valgrind package. Claude Code cloud workers on
  x86-64 Ubuntu 24.04 use the `cloud` sharer of Cygnus's profile. Codex Cloud
  workers on x86-64 Debian 13 count directly on the host and use the
  `cloud:debian 13` sharer, which specifies Debian 13 and Valgrind 3.24.0. Both
  sharers use Cygnus's limits. Counts can differ by a few hundred instructions
  because of the checkout path and environment strings.

  Ignite recognizes a cloud worker when `IGNITE_MACHINE` is `cloud-<session>`.
  For manual Claude Code runs, `CLAUDE_CODE_REMOTE=true` also enables cloud
  profile selection. The build pack from `vl cloud-pack` supplies the count
  build from a recent green commit at `$HOME/targets/count-gate` when that
  target fits. Cargo rebuilds units whose inputs differ. The calibrated gate
  counts once against the profile's limit. A `--relative` run builds and counts
  both revisions. When Cygnus's runtime changes, count at its new revision on
  each cloud runtime before keeping that sharer's entry.

- `just count-gate --relative [<base>]` counts the base commit and this checkout
  on the same host, then prints the `decide` count before and after and the
  change in percent. With no base it counts the commit the work started from:
  where the branch meets `origin/staging`, or `origin/master` when there is no
  staging. It fails when the count rises past the file's `tolerance_percent`. It
  runs only on a Linux host, which counts on itself instead of in a VM, and
  builds the base in a temporary worktree. It needs no calibration. A plain
  `just count-gate` on a Linux host whose tools match no calibration, such as a
  cloud container after an Ubuntu update to one of the shared packages, runs
  this comparison by itself. So "run `just count-gate`" is the one instruction
  for every machine. Tip verification still judges the calibrated bars on the
  fleet's verifiers.

Name benchmark targets by kind: `<subject>_counts`, `<subject>_abba`,
`<subject>_timing`.

## The champion decision benchmark

The only performance that matters is the champion's speed at the decks it plays
(`APP_OPPONENT`, the search the app's opponent runs). Its budget is engine
steps, so fewer instructions per step are the same as a faster or stronger
opponent. `lucca_*` (`vellum_bench::lucca`) therefore measure the champion
making real decisions in the decks the app offers, and spend their instructions
in the same places as a real decision. Never shape the benchmark so a count
looks better.

**The corpus** is in `engine/crates/vellum_bench/corpus/`: `lucca/<a>--<b>.json`
for each of the 36 pairings of `lucca::DECKS` (the eight Legacy decks, the two
deck keys in `lucca::PAIRINGS` order, mirrors included), and `dandan.json` for
Dandân (`forgetful-fish` in `Format::SHARED_DECK`). Each file is
`{"fixture": "lucca-champion-decisions/v1", "decks": [...], "positions": [...]}`,
and a position is a `Checkpoint` taken as a turn began, with its seed, turn and
kind. The `lucca-corpus` binary plays one game per pairing between two
`APP_OPPONENT`s and cuts the positions; a fixed seed rebuilds byte-identical
files. Dandân has four games and two positions each. A position qualifies from
turn 4 on, when its checkpoint is clean (the test `vellum_cli::positions` uses).

**Kinds.** Each pairing has one position of each kind:

- `turn`: the active player's first priority in their precombat main phase, with
  an empty stack and at least two candidates. The champion runs its budgeted
  turn search here, for the first deck of the pairing.
- `reply`: the first decision with at least two candidates of the player who is
  not active (a response, a block, a priority at the end of the turn). The
  champion runs PIMC (determinized sampling over hidden information) here, for
  the second deck.

`lucca::reach` turns a position into its decision, the same way in the
generator, the benchmarks and the tests: it starts the game from the checkpoint,
advances it with the rollout policy under smart stops, and returns the first
decision of the position's kind. A position whose state outgrows `Small` is
searched in `Large`, as the app's `Widening` agent does.

**Miniature settings.** Each decision is made by a fresh champion built as the
app builds it (`vellum_search::deep_family_on`), on one thread, with
`lucca::WORK = 1_000` steps and the benchmark-only `Settings::miniature`, set to
`lucca::MINIATURE` (2 PIMC worlds, at most 4 scoring worlds). It defaults to
off, so the app's champion does not change. `vellum_bench` alone turns it on.

The settings were chosen by trying work 1,000 to 4,000, PIMC worlds 1, 2 and 4
and scoring worlds 2, 4 and 8, keeping those whose `decide` count is 1.2G to
1.8G instructions and picking the smallest largest gap over the phases with at
least 5% of the reference's steps. Only work 1,000 with 2 PIMC worlds stays in
that range: every count at more work is over it, and work 1,000 with 1 world,
whose gap was smaller (11.9 points against 15.4), counted 1.14G. Shares of the
72 pairing decisions' steps:

| Search                                | Rollouts | Trees | Paired check | Dealing | Iterations |
| ------------------------------------- | -------- | ----- | ------------ | ------- | ---------- |
| Reference (`DEEP_WORK`, no miniature) | 72.8%    | 16.6% | 10.2%        | 0.1%    | 0.3%       |
| Benchmark (work 1,000, 2 PIMC worlds) | 88.2%    | 3.1%  | 2.3%         | 6.1%    | 0.3%       |

No combination came within 5 points of the reference. The turn decisions are
measured poorly: below about 300k steps the turn search finishes none of its
proposal lines, so a benchmarked turn decision deals its worlds and stops, about
100 steps each, and nearly all the counted work is the reply decisions' PIMC.
The scoring world count changes nothing at these budgets. Change a setting only
by repeating this procedure and recording the new shares here.

**The benches.**

- `lucca_counts` (Gungraun) counts only `choose`. Loading the corpus, `reach`
  and building the agent run with Callgrind collection off
  (`vellum_bench::callgrind`). The `decide` group has one benchmark per pairing
  (`decide::<a>_<b>`, hyphens as underscores), each counting that pairing's two
  decisions, and the gate is the sum of the group. The `dandan` group has one
  benchmark counting Dandân's eight decisions, a trend with no bar. The
  `profile` group holds ungated subjects for `callgrind_annotate`: `rollouts`
  (the champion's softmax rollouts from each reached decision, four apiece),
  `next_apply` (the engine alone, replaying those rollouts' answers) and
  `policy` (the rollout policy alone, on sampled decisions). `just count-gate`
  counts only `decide` and `dandan`; `just bench-count` counts everything.

- `lucca_steps` prints one JSON line per pairing,
  `{"pairing": "<a>--<b>", "steps": N}`, and one for Dandân, which the gate
  divides counts by. It also prints the share of the steps each search phase
  took. `-- --reference` searches the 72 pairing decisions at `DEEP_WORK` on
  every core with no miniature and prints each line's largest gap from it;
  `--work`, `--pimc` and `--scoring` try other settings.

- `lucca_timing` (Criterion) and `lucca_abba` time the same decisions.

- **Profile** with the counts: after `just bench-count`, `callgrind_annotate` in
  the VM reads a `profile` subject's exclusive cost by symbol from the Gungraun
  output under `$HOME/gungraun/<worktree>/vellum_bench/lucca_counts/`.

**Pins.** `lucca::tests::corpus_never_changes` pins the hash of every file and
each reached state's `canonical_hash`. `decisions_never_change` runs the 72
pairing decisions and Dandân's eight natively at the chosen settings and pins a
hash of each choice (as a `vellum_session::save::Chosen`) and the steps it
spent. A change that moves either updates the pin in the same change and names
the reason, as `count-gate.toml` says. Every input is seeded with
`vellum_engine::rng::SplitMix64`, and a benchmarked search runs on one thread,
so the moves do not depend on the thread count.

**The per-deck report.** A deck's instructions per step are the sum of the
counts of the pairings containing it divided by the sum of their steps (a mirror
counts once). `just count-gate` prints a table with each deck's instructions per
step and its ratio to the median of the eight decks, and prints the Dandân count
beside the total. It is how a deck that costs more than the others shows.

**The trends.** `tools/src/vellum_tools/ignite/count_trend.py` keeps the gated
total's history under `$VELLUM_CACHE/ci/counts/<verifier>/`, and files
`count-lower` and `count-creep` tickets from it. It also keeps two series there.
`champion-decks` holds one value per deck per tip, and a deck whose instructions
per step are more than 2% above its lowest since the bar last moved files a
`count-creep` ticket naming the deck, even while the total passes.
`champion-dandan` is tracked and files nothing. Ignite reports the check as
`counts:champion`, with the per-deck table in its detail.

**A deck joining the pool.** When a deck is added to `lucca::DECKS`, regenerate
the corpus under the next fixture version (`lucca-champion-decisions/v2`),
keeping two positions per pairing while the cygnus total stays at most 1.8G
instructions and dropping to the `turn` position alone otherwise. Record a bar
on every verifier, which is reason 6 in `count-gate.toml`. If the new deck's
instructions per step are more than 1.5 times the pool median, the landing files
a `tier:high` ticket to profile it.

### Calibrating instruction counts

Run `just bench-count` once to provision `vellum-bench` in Lima or WSL. Then run
`just count-gate --environment` to get the registered Ignite verifier ID and the
versions of the tools in that guest. The gate reports an incomplete result when
the verifier has no profile or the observed runtime differs from it.

Measure an accepted revision in an Ignite lease. Run the champion benchmark
twice with `just bench-count --bench lucca_counts -- --output-format=json` and
sum the `Ir` counts of the `lucca_counts::decide::*` benchmarks, which are the
gated total. Check that the two sums agree. The command's captured output is
truncated, so redirect it to a file inside the command (`sh -c '... > file'`)
and sum from the file. For a new profile, record the higher count under
`profile.<verifier>.limits.instructions`. For an existing profile, follow the
rules in `count-gate.toml` before changing its bar. Record the full revision,
fixture ID and observed runtime in the profile. Cygnus (x86-64 native) has
2,274,117,603, Jarvis (ARM64 Lima) 2,156,634,547 and Multivac (`m-2c8c786b`,
ARM64 Lima) 2,645,499,487. Multivac's runtime matches Jarvis's, but the bars
were taken at different revisions, so neither stands in for the other.

Run `just count-gate` on that verifier. Confirm that the steps and counts of
every pairing are present and that an intentionally lower limit makes the same
measurement fail. Restore the intended limit before committing. When the corpus
is regenerated or a deck joins the pool, update the fixture ID and recalibrate
on each verifier. A toolchain, runner or guest change requires a new observed
runtime and an accepted measurement. Previous trend files stay under
`$VELLUM_CACHE/ci/counts/<verifier>/<calibration digest>.jsonl`.

Champion and Vellum 3D checks can use `vellum_tools.calibration.select` with a
TOML or JSON mapping keyed by verifier ID. Each entry has `revision`, `fixture`,
`runtime` and `limits`. Each caller supplies its fixture ID, probes the runtime
that will run the measurement and validates its own limits. Use `Profile.digest`
in the machine-relative Ignite listing and to scope the trend. Runtime or
profile errors give setup or incomplete results.

To qualify a new verifier, run
`ignite test --rerun counts:* client-frame-counts:*` on it. Record the verifier,
checkout revision, and selected guest profiles. A cached pass from another
verifier or calibration cannot establish the new baseline. See
[qualifying cygnus's checks](ignite.md#qualifying-cygnuss-checks).

[Frame calibrations](vellum-3d.md#frame-calibrations) describes the native and
Callgrind profiles for Vellum 3D.

## Determinism

A benchmark that does different work on different runs can't detect a small
change, however carefully it's timed.

- **Seed every input, with a fixed algorithm.** `vellum_bench::rng::SplitMix64`
  gives the same numbers for a seed forever. Don't use `rand::thread_rng`
  (unseeded) or `StdRng` (its algorithm may change between `rand` releases).
- **Pin the inputs with a test.** `example::tests::inputs_never_change` fails if
  the generated pools change, which would quietly invalidate every saved
  baseline.
- **No randomly seeded hashing in measured code.** `std::collections::HashMap`
  seeds its hasher per process, so iteration order and collisions differ run to
  run, and so do instruction counts. Use a fixed-seed hasher or a `BTreeMap`.
- **Test that old and new agree** (`example::tests::old_and_new_agree`). A
  faster wrong answer is the most common "optimization".
- **Build inputs outside the measurement.** Gungraun evaluates `#[bench::id(…)]`
  arguments before counting starts; in Criterion use `iter_batched` when each
  iteration needs fresh input.
- **`black_box` inputs and outputs**, so the compiler can neither precompute the
  work nor discard it. Return something that depends on all of it
  (`example::over_pools` folds every curve into one number).
- **One thread**, unless parallelism is the subject: scheduling isn't
  repeatable.
- **Vary the inputs.** Calling a function on one small input lets the branch
  predictor memorize it; the example runs 64 different pools per call.

## Instruction counts: Gungraun

Gungraun runs each benchmark once under Valgrind's Callgrind, which simulates
the CPU and counts every instruction. The example's output:

```text
example_counts::mana_curve::new pools:(…)
  Instructions:                     12160|12160      (No change)
  Comparison with old pools:(…)
  Instructions:                     32107|12160      (+164.038%) [+2.64038x]
```

The left column is old and the right new: old runs 2.6 times the instructions,
almost all of it the allocator. Each run is also compared with the previous run
of the same benchmark ("No change"), so editing code and running again shows the
effect directly.

The VM:

- Under Lima, `vellum-bench` is ARM64 Ubuntu on Apple's virtualization, with
  four CPUs and 4 GiB. It mounts only the main checkout, read-only. Under WSL,
  it is a dedicated x86-64 Ubuntu distribution. WSL receives the checkout as a
  tar archive and builds from its ext4 filesystem. Lima uses the same transfer
  when it cannot see the worktree. The transfer keeps unchanged source mtimes so
  Cargo can reuse artifacts. `vl bench-count` installs Valgrind, the Rust pinned
  in `rust-toolchain.toml` and the `gungraun-runner` matching `Cargo.lock`.
- Each worktree builds into a target directory of its own in the VM, so it
  counts its own code: Cargo names the engine's artifacts the same in every
  worktree and trusts file times. A new one starts as a copy of the count gate's
  warm directory, rebuilding only the workspace; those of removed worktrees are
  deleted.
- Runs take turns: a run waits on a lock in the VM ("another bench-count run is
  using the VM") while another provisions, builds or counts. Each worktree keeps
  its own Gungraun results, so "No change" compares with that worktree's
  previous run, not another's.
- It keeps running between uses. `limactl stop vellum-bench` frees its memory;
  `limactl delete vellum-bench` removes it (the next `just bench-count`
  recreates it).

Writing one: see `benches/example_counts.rs`. Gungraun is a Linux-only
dev-dependency, so the benchmark is `#[cfg(target_os = "linux")]` with a stub
`main` elsewhere. Same `#[bench::<id>]` ids plus `compare_by_id = true` print
new against old. Gungraun's macros reject doc comments on benchmark functions.

What counts don't tell you:

- **Instructions aren't time.** A cache miss costs hundreds of cycles; a
  mispredicted branch a dozen; a division more than an addition. "Estimated
  Cycles" is a crude model of that.
- **The VM runs Linux with musl.** It's the same arm64 instruction set we ship,
  but musl, not macOS, provides `malloc`, so allocation-heavy code counts
  differently from how it runs in the app.

Counts show what changed. Native wall-clock timings measure the effect.

## Timing on macOS and Windows

### Timing under load

`just bench` times under whatever load the machine has. It builds first, then
logs how much of the CPU is in use and which compilers are running (`rustc`,
`cargo`, `clippy-driver`, `clang`, `swift-frontend`). On macOS it also logs the
five busiest processes. It samples the load again after timing. It refuses to
time on battery or in macOS Low Power Mode or Windows Energy Saver. On macOS it
also checks thermal and performance warnings and CPU speed limits.

`--force` times anyway, for checking that a harness works, not for numbers you
keep.

To get an answer you can trust under load:

- **Count instructions first.** Counts don't depend on load at all.
- **Compare old and new in one executable** with the ABBA harness, never two
  runs taken minutes apart. Other sessions' load at any moment lands on both
  versions within the same round, so it adds noise to the ratio but no bias.
- **Read the spread, not one number.** The harness reports the median ratio of B
  to A and its 95% confidence interval. Start at the default 300 rounds and
  double `--rounds` until the interval is narrower than the effect you care
  about. Many rounds disturbed by other load are expected; the median and the
  interval already allow for them.
- **Treat absolute times as rough.** Criterion's times per call move with the
  load, so compare its baselines only alongside the load each run logged.
- **For whole programs** (builds, tournaments, the scale rehearsal), report
  CPU-seconds beside wall time, use the load-adjusted clock that the checks use
  (`tools/src/vellum_tools/clock.py`: wall time divided by the load beyond the
  cores and by the machine's speed factor), and alternate old and new runs (A B
  B A) for several rounds, reporting the median and the range.

### Core performance classes

Apple silicon has two core types that run the same code at different speeds.
`sysctl hw.perflevel0` is the faster kind and `hw.perflevel1` the slower: 6
"Super" and 12 "Performance" cores on an M5 Max, "Performance" and "Efficiency"
on earlier chips. A benchmark whose thread moves between them measures the move.

macOS can't pin a thread to a core. It places threads by quality-of-service
class, and keeps user-interactive threads on the fastest cores while one is
free. So:

- Call `vellum_bench::cores::prefer_fastest_cores()` before timing (the example
  benchmarks do, first thing in `main`).
- Stay single-threaded, or use at most as many threads as `hw.perflevel0` has
  cores.
- Expect other load to take the fast cores at times. The ABBA harness counts a
  round with a block more than 25% off its version's median as disturbed (a
  slower core or an interruption), and notes when over a tenth of the rounds
  were. Its median and interval allow for them; more rounds narrow the interval.

On Windows, `prefer_fastest_cores()` raises the calling thread's priority and
requests the available CPU sets with the highest efficiency class. On CPUs with
one class, it raises the priority and leaves Windows to place the thread.

### Old against new: the ABBA harness

Criterion times old to completion and then new. Anything that drifts in between
(temperature, clock speed, a background process waking up) lands on one side and
looks like a difference.

`vellum_bench::abba::compare` instead times both versions in one executable, in
blocks of about 5 ms, in the order A B B A (B A A B on odd rounds), for 300
rounds:

- Both versions' blocks share the same average time in every round, so drift
  that's roughly linear over a round cancels.
- Alternating the order cancels any advantage of going first, such as warm
  caches.
- Each round gives one ratio, B over A. The report is the median ratio, with a
  95% confidence interval from order statistics, so a few interrupted rounds
  barely move it.
- Blocks of milliseconds dwarf the clock's 42 ns resolution on Apple silicon.

```text
mana_curve (A old, B new): A 1.8µs, B 1.1µs per call
  B/A = 0.6400 (95% CI 0.6383 to 0.6411; 30 ABBA rounds of 4096 calls per block)
  B is 36.0% faster
```

The interval decides it: entirely below 1 means B is faster, entirely above
means slower, and spanning 1 means no difference detected. Raise `--rounds`
until the interval is narrower than the effect you care about.

To use it, keep the old version next to the new while you work (as in
`example.rs`), and write a short `harness = false` benchmark like
`benches/example_abba.rs`. Delete the old version once you've decided.

To track absolute ABBA timings over time, save a named run and compare a later
run on the same machine with the same benchmark and harness flags.

```bash
just bench --bench example_abba --save-abba-baseline before
just bench --bench example_abba --abba-baseline before
```

The comparison shows the prior and current times per call, B/A ratios and
intervals. Each interval describes its own run. Use the interleaved A/B
comparison within one executable to measure the speedup from a code change.

### Criterion

`benches/example_timing.rs` raises Criterion's defaults: 5 s warm-up, 20 s
measurement, 200 samples, changes under 2% called noise, and significance at 1%.
Save a baseline before a change and compare after:

```bash
just bench -p vellum_bench --bench example_timing -- --save-baseline before
```

```bash
just bench -p vellum_bench --bench example_timing -- --baseline before
```

The two runs are minutes apart, so drift between them, including any change in
the machine's load, is exactly what this compares. Trust a small change only
when counts and ABBA agree.

`just bench` keeps Criterion and ABBA baselines in
`$VELLUM_CACHE/bench/<os>-<arch>-<hostname>/` under `criterion/` and `abba/`.
They are shared by worktrees on the same machine, including on Windows.
Criterion honors `CRITERION_HOME` if you set it. Point it at an earlier
checkout's `engine/target/criterion` directory to use baselines saved there.

## The drag benchmark

The client's `drag-hand` drive script (`client/drive/drag-hand.drive`) drags
cards back and forth in the hand for 20 seconds. Its header gives the commands.
`just client frames` then prints, beside the late frames, two numbers for the
pointer events while the button was held: the longest gap between two of them,
and how many gaps over 50 ms ended in a jump of more than 60 points. A jump
after a gap is a stall the player saw: the dragged card stood still and then
leapt to the pointer, while frames kept coming on time. Compare both numbers,
and the late share during drags, under the machine's normal load and with busy
threads added (`--load 18`).

A drive script makes its own events, so a headless run shows only stalls inside
the app. In a real window on macOS each pointer line also carries the time the
system stamped the event (`os_ms`), and the report says how many stalls had the
same gap between those stamps (the system sent no events) and how many did not
(the app took them late). A player's bug report holds that window's frame log.

## Optimizing something, step by step

1. Write the benchmark against the current code, with deterministic inputs, and
   a test that pins them.
2. `just bench-count` for a starting count.
3. Write the new version next to the old; test that they agree.
4. `just bench-count`: did the instructions drop, and where? Look at the cache
   lines too.
5. `just bench` with an ABBA benchmark: is the interval below 1? If it spans 1,
   raise `--rounds` before concluding there is no difference.
6. If counts and time disagree, find out why before deciding: usually memory
   (counts miss cache misses) or the allocator (the count benchmarks use musl).
7. Delete the old version. Keep the `_counts` and `_timing` benchmarks for
   regressions.

## Pitfalls

- **Code layout.** An unrelated change can move a hot loop across a cache-line
  or page boundary and shift its time by a few percent. Counts don't move. Be
  skeptical of timing differences under about 2% that counts don't show.
- **`just bench` builds the `search` profile** (fat LTO, `panic = "abort"`,
  `codegen-units = 1` and a machine-specific CPU), as the headless research
  binaries are built. `--profile bench` inherits the engine workspace's
  `release` profile; `just bench-count` uses it, since Valgrind's CPU is not the
  M4. Never benchmark a debug build.
- **Use deterministic work counts in checks.** Wall-clock timings depend on what
  else the machine is running. For native rendering, see
  [Vellum 3D frame gates](vellum-3d.md#performance-gates).
