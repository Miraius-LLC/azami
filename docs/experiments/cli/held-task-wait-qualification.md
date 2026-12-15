+++
date = "2026-12-15"
topic = "cli"
trial_kind = "latency"
title = "Qualify five-second Task wait holds"
status = "In progress"
reason = "Test the fixed hold against the registered latency, idle cost, CPU, and drain limits."
+++

# Qualify five-second Task wait holds

## Preregistration

Follow the [original hold experiment](held-task-wait.md) and its fixed-hold
diagnostic. Test baseline `1b0e5177` and candidate `f58d6f5d` on one shared
macOS arm64 host with disposable loopback PostgreSQL and synthetic panes.
Use the same test-profile CLI and Server builds and the pinned
[held wait fixture](held-task-wait-fixture/run.sh). The binary digests,
load and observed timestamps belong in the original sample journal.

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

## Conditions

Live CLI children and a Server fixture used disposable loopback HTTP and
PostgreSQL 19.0. The host is a shared arm64 macOS development machine
with 18 logical CPUs and 64 GiB memory. The fixture used Cargo test
profile, synthetic verified panes and fresh databases per sample. It
had no quiet reservation. The numeric journals record actual load,
toolchain version and executable hashes. The concurrent fixture uses
the same pinned source revisions with [additional test-only telemetry](held-task-wait-qualification-fixture/extend.ts).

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

The registered five-cohort comparison is running.

### Original data

| Journal | SHA-256 |
| --- | --- |
| [Idle cost](held-task-wait-qualification-fixture/idle.txt) | `7ef131a9f279bd51fda150c60d41fd38d66e8f0ec6f8b63aeff0a245abc9149b` |
| [CPU pairs](held-task-wait-qualification-fixture/cpu.txt) | `d23a5640a4a28d7c0d4f589427b9db6a84b2884970504fa90a952401b2c0f649` |
| [32 waits and drain](held-task-wait-qualification-fixture/concurrent.txt) | `24d3589272192edc9c094b16ed78a7cd21c2a0553bfd0b5ec95c97aaa2a2d872` |

The CPU runner was stopped after the last CPU pair to run the
concurrent fixture and is preserved with its first latency warm-up.
The separately started latency runner owns the measured latency pairs.

## Decision

In progress.

## Revisit conditions

Repeat any unqualified cohort with the same Revision, workload, time
limits, and original adoption thresholds.

### Concurrency fixture and comparison statistic

The test-only [overlay](held-task-wait-qualification-fixture/extend.ts)
adds [32 simultaneous CLI waiters](held-task-wait-qualification-fixture/concurrent.rs)
to the same disposable fixture. The Server sees 32 distinct reader
handles, and the candidate records all 32 reservations in use. Apply
the overlay after the historical instrument and pacing overlays to both
source copies. Use the actual SIGTERM path of the disposable in-process
Server and record signal-to-serve-return. Restart the same fixture,
restore verified observations, and require each wait's expected Result.
Record query counts after the initial reads, before the foreground
write or shutdown. The pass boundary is unchanged reader authority,
successful shutdown and no increase beyond ordinary baseline variance.

The [summary](held-task-wait-qualification-fixture/summarize.ts) uses the
95th percentile of absolute paired A/A differences as the spread.
CPU uses milliseconds per wall second with the median paired A/B
difference and a limit of the greater of 10 percent of baseline median
CPU and A/A spread. Latency uses the nearest-rank p95 with ten pairs.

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
