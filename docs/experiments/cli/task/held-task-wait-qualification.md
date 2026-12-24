+++
date = "2026-12-16"
topic = "cli"
trial_kind = "latency"
title = "Qualify five-second Task wait holds"
status = "Adopted"
reason = "The candidate passed the registered gates, received approval, and was integrated and deployed."
+++

# Qualify five-second Task wait holds

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/held-task-wait-fixture`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-fixture), [`docs/experiments/cli/held-task-wait-qualification-fixture`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-qualification-fixture).

## Preregistration

Follow the [original hold experiment](held-task-wait.md) and its fixed-hold
diagnostic. Test baseline `1b0e5177` and candidate `f58d6f5d` on one shared
macOS arm64 host with disposable loopback PostgreSQL and synthetic panes.
Use the same test-profile CLI and Server builds and the pinned
[held wait fixture](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-fixture/run.sh). The binary digests,
load and observed timestamps belong in the original sample journal.
The measured entry points are the CLI wait loop, the prepared wait RPC,
and the Server drain path. [CLI batch loop](../../../../apps/azami/src/main.rs#L3239),
[prepared wait](../../../../apps/server/src/workers/formation_entry.rs#L1180),
[Server drain](../../../../apps/server/src/lib.rs#L271).

1. Use the existing 15-second idle fixture with one A/B pair each for
   1, 8, 9 and 12 Tasks. Count command SQL exchanges and wait batch RPCs.
   Stop if any candidate exceeds 7/39, 4/27, 8/43 and 8/43, respectively.
2. Qualify time from successful commit to exact matched body for 1, 8,
   9 and 12 Tasks and the last-target pre-subscription race. Use ten
   A/A pairs and ten A/B pairs per cohort with alternating A/B order.
   The first measured pairs follow one warm-up per revision. Retain
   invalid samples and use nearest-rank p95. Require p95 at most 500 ms
   and an improvement beyond A/A spread in the ordinary idle cohorts.
   The pre-subscription race must observe the committed Result without
   waiting another sweep.
3. Compare ten A/A and ten A/B pairs of fixture process CPU with 40
   unrelated Progress writes, using the same fixed write spacing.
   Record CPU milliseconds and wall time. Use the original greater-of
   10 percent and A/A spread stop boundary. A single difference at
   the measurement step cannot qualify or disqualify the candidate.
4. Use 32 concurrent waiters sharing one Team and one Task. Verify all
   readers open, existing Result body authority survives, and foreground
   writes continue while readers are idle. Count wait RPCs and SQL
   exchanges. Measure graceful shutdown with no Report pending while the
   32 waiters are active. Verify the old Server exits successfully within
   the existing two-second drain budget plus uncontended fixture exit
   overhead, and compare A/A variance and A/B elapsed shutdown. Keep
   measurements separate from process-kill tests.

Collect the targeted crate checks and PostgreSQL report/count fixtures.
Use the shared heavy-check queue. Run one owned comparison workload at
a time. Stop on an unauthorized or missed committed body or a
reproducible cost or drain regression. Keep incomplete attempts and do
not adopt on incomplete qualification.

### Concurrency fixture and comparison statistic

The test-only [overlay](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-qualification-fixture/extend.ts)
adds [32 simultaneous CLI waiters](../held-task-wait-qualification-fixture/concurrent.rs)
to the same disposable fixture. The Server sees 32 distinct reader
handles, and the candidate records all 32 reservations in use. Apply
the overlay after the historical instrument and pacing overlays to both
source copies. Use the actual SIGTERM path of the disposable in-process
Server and record signal-to-serve-return. Restart the same fixture,
restore verified observations, and require each wait's expected Result.
Record query counts after the initial reads, before the foreground
write or shutdown. The pass boundary is unchanged reader authority,
successful shutdown and no increase beyond ordinary baseline variance.

The [summary](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-qualification-fixture/summarize.ts) uses the
95th percentile of absolute paired A/A differences as the spread.
CPU uses milliseconds per wall second with the median paired A/B
difference and a limit of the greater of 10 percent of baseline median
CPU and A/A spread. Latency uses the nearest-rank p95 with ten pairs.

## Conditions

Live CLI children and a Server fixture used disposable loopback HTTP and
PostgreSQL 19.0. The host is a shared arm64 macOS development machine
with 18 logical CPUs and 64 GiB memory. The fixture used Cargo test
profile, synthetic verified panes and fresh databases per sample. It
had no quiet reservation. The numeric journals record actual load,
toolchain version and executable hashes. The concurrent fixture uses
the same pinned source revisions with [additional test-only telemetry](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/held-task-wait-qualification-fixture/extend.ts).
The baseline and candidate CLI SHA-256 values in the idle, CPU and
latency runs were
`fbb648dd2ea30e1ba0c3cd90e80df46a054e4d6e820cfcf057f24c3207f5d9a0`
and `368597e4bced1269a4daacfafec424518840ab30d3c058bab418a58cc7d9dc14`.

## Results

### Idle resource gate

| Tasks | Base batch RPCs | Candidate batch RPCs | Base SQL exchanges | Candidate SQL exchanges |
| --- | ---: | ---: | ---: | ---: |
| 1 | 7 | 3 | 39 | 23 |
| 8 | 4 | 3 | 27 | 23 |
| 9 | 8 | 3 | 43 | 23 |
| 12 | 8 | 3 | 43 | 23 |

Each row is one successful A/B pair at a 15-second CLI deadline. All
four were within the preregistered limits. The candidate used one
reader preparation and requested a five-second hold on all three
observed batches.

### Unrelated Progress

Ten A/A and ten alternating A/B pairs completed, each with 40 writes.
Median fixture CPU was 92.3 to 91.5 ms per wall second. The median
paired change was −0.6 ms per wall second and the 95th percentile
absolute A/A difference was 7.2 ms per wall second. The median change
was within both A/A spread and the 10 percent boundary. Descriptive
p95 was 97.0 versus 108.7 ms per wall second. The high candidate
observation did not recur near that value in another pair.

### 32 concurrent waits and shutdown

Three completed A/A and three completed A/B pairs per cohort,
plus a warm-up on each revision. In the 32-wait cohort, all waiters
received the expected Result, and the candidate returned its body in
each wait. Both revisions had 32 batch reads and 480 SQL exchanges
through the initial snapshots. PostgreSQL showed ten connections,
zero active queries and zero sessions idle in a transaction when
probed after those snapshots. A concurrent Report write took a
median of 34.2 to 31.3 ms (observed maxima 43.5 and 31.8 ms).

After SIGTERM with 32 readers and no Report yet, signal-to-serve-return
medians were 3.8 and 3.5 ms (observed maxima 18.6 and 15.5 ms). The
median paired change was −0.3 ms, against a 1.0 ms absolute A/A
difference at p95. The candidate had 32 reserved holds at the
signal. Both revisions completed below the unchanged two-second
drain budget. On restart all 32 readers received the committed Result.

### Commit-to-body latency

All five cohorts completed ten A/A and ten alternating A/B pairs.
Values are milliseconds from successful commit to matching body.
For the baseline this includes the separate Task read. With ten
samples the nearest-rank p95 and p99 are the observed maximum.

| Cohort | A/A p95 difference | Base p50 / p95 / p99 | Candidate p50 / p95 / p99 |
| --- | ---: | ---: | ---: |
| 1 Task | 16.1 | 5008.8 / 5018.7 / 5018.7 | 5.9 / 7.7 / 7.7 |
| 8 Tasks | 17.5 | 5009.9 / 5020.1 / 5020.1 | 5.9 / 6.6 / 6.6 |
| 9 Tasks | 14.0 | 5012.6 / 5021.4 / 5021.4 | 5.3 / 5.9 / 5.9 |
| 12 Tasks | 55.3 | 5003.7 / 5021.9 / 5021.9 | 6.1 / 7.0 / 7.0 |
| 12 Tasks, commit before subscription | 12.6 | 28.8 / 43.9 / 43.9 | 11.6 / 15.5 / 15.5 |

The four ordinary waits met the p95 threshold. Each p95 improvement
exceeded its baseline A/A spread. Timing depends on the
fixture host and load. The race was gated before subscription to the
whole 12-Task batch and checked the body of the last Task.

### Verification

Nextest passed 664 tests with 27 skipped. The dedicated PostgreSQL
round-trip and Report fixtures, Clippy, formatting, command surface
with rendered help, strict OpenSpec and tracked documentation passed.
The shared workspace's full mise check and the TLS cohort were not run.


### Original data

| Journal | SHA-256 |
| --- | --- |
| [Idle cost](../held-task-wait-qualification-fixture/idle.txt) | `7ef131a9f279bd51fda150c60d41fd38d66e8f0ec6f8b63aeff0a245abc9149b` |
| [CPU pairs](../held-task-wait-qualification-fixture/cpu.txt) | `d23a5640a4a28d7c0d4f589427b9db6a84b2884970504fa90a952401b2c0f649` |
| [32 waits and drain](../held-task-wait-qualification-fixture/concurrent.txt) | `24d3589272192edc9c094b16ed78a7cd21c2a0553bfd0b5ec95c97aaa2a2d872` |

| [Latency pairs](../held-task-wait-qualification-fixture/latency.txt) | `9ba7a8a0d2ee7724c40657f59fb8bd58b65dd71c1e4fd1035f1562778e049572` |

The CPU runner was stopped after the last CPU pair to run the
concurrent fixture and is preserved with its first latency warm-up.
The separately started latency runner owns the measured latency pairs.

### Candidate size

The candidate has 374 added and 127 removed product Rust lines against
`1b0e5177` (net 247), excluding tests and generated bindings. The
second pacing fix contributes 15 additions and 13 removals to the
original candidate on that basis. The review retained the following
responsibilities for the timed candidate:

| Product area | Added / removed | Reason |
| --- | ---: | --- |
| CLI executable | 158 / 91 | Share the verified-reader setup and retry path across metadata and exact body reads, switch between held and paced sweeps, and preserve the overall deadline. |
| CLI report state and output | 58 / 4 | Preserve the matched Report's predecessor and unconsumed cursor and render the body or the exact follow-up command. |
| CLI help | 1 / 1 | Explain inline report bodies at the registered command. |
| Server Formation entry | 102 / 22 | Subscribe before the authorized read, reuse phase and observation checks on recheck, and release immediately at quiescing. |
| Server Worker registry | 20 / 1 | Bound held requests and retain only active Team signal receivers. |
| Server report write | 7 / 2 | Signal both write entry points after the application commit succeeds. |
| Server report read | 8 / 1 | Reuse validated page positions and limit the requested retained body page. |
| Application reads | 8 / 2 | Apply the page limit before fetching retained bodies under existing authority. |
| Client report reader | 8 / 2 | Share invocation and unary deadlines and fall back when the configured unary budget is too short. |
| Protocol helpers | 4 / 1 | Share the 16-Task limit, five-second bound and encoded response accounting. |

The candidate already reuses the existing wait proof, body RPC, drain
watch and poll fallback. A separate body selector would repeat the
match rules. Removing reader renewal, continuation or typed failure
handling would change observable behavior. No additional product
change was introduced in the qualification branch.

For the 32-wait capacity cohort, sample PostgreSQL connection count,
active queries and connections idle in a transaction after the initial
snapshots and before the foreground write. This query observes only the
fixture database and excludes its own connection. Run three A/A and
three A/B pairs for the capacity and graceful drain cohorts, with one
warm-up per arm.

## Decision

The qualification found that the fixed candidate met the registered
loopback resource, p95, CPU and drain gates. Coordinator approval was
pending at the time.

### 2026-12-16 deployment follow-up

The coordinator approved the candidate. It entered `develop` and is
in use in the deployed environment.

Six deployed waits returned 635, 586, 774, 566, 566 and 736 ms after
the Report was recorded, a range of 566–774 ms. Each sample subtracts
the Ledger's Report recording timestamp from the command's exit
timestamp. These observations use deployment clocks and are separate
from the loopback qualification.

## Revisit conditions

Repeat the matrix at the same entry points and thresholds after changes
to the wait or drain path. Use a dedicated TLS fixture to qualify the
TLS deployment before drawing conclusions about its latency.
