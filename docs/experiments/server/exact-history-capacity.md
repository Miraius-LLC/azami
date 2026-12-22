+++
date = "2026-12-21"
topic = "server"

[[trials]]
trial_kind = "memory"
date = "2026-12-21"
topic = "server"
title = "Measure exact Event vector capacity in the Linux Server"
status = "On hold"
reason = "Warm RSS fell 22.77–24.44 MiB in both Linux pairs, beyond the 1.43 MiB baseline width. Recommend integration."
revisit_when = "Repeat the paired fixture on a representative Event mix if effects are within baseline variation."
anchor = "memory"

[[trials]]
trial_kind = "latency"
date = "2026-12-21"
topic = "server"
title = "Compare cold and warm reads with exact Event vector capacity"
status = "On hold"
reason = "Cold and warm read-time differences stayed inside the baseline width and the response bytes matched."
revisit_when = "Repeat the matched read workload if ordinary latency variation obscures the result."
anchor = "reads"
+++

# Exact history capacity in the Linux Server

## Preregistration

Use `4ed5798d` as A and the same source with exact known capacities in
`decode_history` and bounded history-tail compaction as B. Build both
with the same locked dependencies and Cargo release profile. The
Server runs on Linux x86-64 using glibc and two Tokio worker threads,
against a dedicated localhost PostgreSQL 19 cluster. The fixtures
use the nine-Team distribution from the
[committed-history trial](../storage/committed-history-reads.md).
Seed 80,000 synthetic Events from separate process setup before each
timed sample. Use a fresh copy of the same seeded database per Server
process. Keep all window and operator identities synthetic. No action
reaches a deployed Server, database, or Worker.

### Workload and comparison

1. Use a single shared-check slot on the Linux development runner.
   Run A1 and A2 first to estimate ordinary spread. Then alternate the
   pair order A3/B1 and B2/A4. There is no candidate-only warm-up. Each
   process clears its cache by fresh startup. Record artifact SHA-256,
   process placement, load and wall-clock interval with each sample.
   Exclude any sample overlapping the announced ordinary Worker
   replacement and repeat the whole affected pair.
2. Sample per-process Linux `smaps_rollup` RSS and Anonymous at readiness
   and after three ordered waves of nine authorized Team status reads.
   Use the first read of the 37,700-Event Team for cold latency. Use
   the 18 reads in the two subsequent waves for warmed p50 and p95.
   Time from request write to complete response on an established
   loopback HTTP connection for the warm observations. Use identical
   Protobuf request and response bytes at like-for-like phases.
3. After measuring warm reads, append two synthetic Events to the
   largest Team and read again. Append another 32 single Events,
   reading after each. This exercises both a one-Event suffix and a
   33-row compacted tail. Check total Event count, response digests,
   retained chunk count, and allocated-but-unused Event slots before
   and after the append. The output observers run identically in
   both binaries. Fixture writes are serialized after the measured
   read waves. Report unsupported or failed runs separately.
4. Use the absolute A1–A2 difference for each reported metric as
   the initial noise floor and show the observations from both A/B
   pairs. Mark any effect inside noise as indeterminate. Recommend
   adoption only if warmed memory falls beyond the A/A width in
   both pairs, responses and Event counts agree, and warmed latency
   does not regress by more than A/A variation in both pairs.
   Expect no systematic startup difference.

The prior macOS memory attribution in `e57a0955:docs/experiments/server/isolated-server-memory-breakdown.md` reported 38.47 MiB of live allocation savings from compacting a
warmed cache, with almost no immediate RSS reduction. Use the present
Linux trial to test whether reserving the right size at initial
allocation lowers resident usage. This does not change the cache
weight, eviction limit, query shapes, or Event history semantics.

## Conditions

Both release binaries used Rust 1.100.1, Linux x86-64, GNU libc 2.44,
32 logical CPUs on the development host, two Tokio worker threads,
and PostgreSQL 19.0 in a new loopback cluster. The release Server and
kernel allocator path were used throughout. This is the Linux glibc
allocator family used by the deployed Server. The deployed image's
glibc build, co-resident work, fixture Event mix, and other operational
conditions can differ. No claim is transferred to its earlier RSS.

The same synthetic import ran once per measurement batch. PostgreSQL
cloned it for each process. The phases were A1, A2 at 02:19:44–02:20:02
JST and A3, B1, B2, A4 at 02:21:27–02:22:03 JST, December 21.
One-minute load at sample ends was 7.262–8.400 for A/A and 3.807–5.598
for A/B. Unrelated load was not controlled. No sample overlapped the
announced replacement after 02:40. Both batches ran in a shared-check
slot. The binary hashes and exact timestamps are in
[the A/A originals](exact-history-capacity/aa/) and
[the A/B originals](exact-history-capacity/ab/).

The production change reserves the number of input rows in
[`decode_history`](../../../packages/storage/src/ledger.rs#L5323).
The same reasoning applies to
[tail compaction](../../../packages/storage/src/ledger/writer_history.rs#L142),
where the bounded chunks already reveal the exact Event count.
There is no preliminary SQL count. A large initial chunk is still
shared when a small suffix arrives.

## Results

### Memory

Readings are process RSS and `Anonymous` from Linux
`/proc/PID/smaps_rollup`, in MiB. An arrow in the pair columns always
reads A → B even for the pair performed B → A.

| Measure | A1 | A2 | A/A width | A3 → B1 | A4 → B2 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Startup RSS | 25.22 | 25.15 | 0.07 | 24.78 → 23.34 | 24.90 → 23.31 |
| Startup Anonymous | 3.516 | 3.512 | 0.004 | 3.516 → 3.512 | 3.512 → 3.516 |
| Warm RSS | 124.99 | 126.42 | 1.43 | 133.21 → 108.77 | 133.37 → 110.61 |
| Warm Anonymous | 100.55 | 101.90 | 1.35 | 109.17 → 86.50 | 109.11 → 88.37 |

Warm RSS fell **24.44 and 22.77 MiB**, and warm Anonymous fell
**22.66 and 20.74 MiB**. Both memory changes clear their A/A widths
in both orders. The startup Anonymous differences are within the
baseline width. Startup RSS also differed, before any history was
decoded. That difference cannot be explained by Event vector capacity.
Comparing each process's rise from its own startup RSS still yields
**23.00 and 21.18 MiB** less growth in B.

All six processes retained 80,000 warmed Events and 80,034 after
the append sequence. A reserved 40,402,944 bytes (38.53 MiB) of
unused Event slots immediately after warming. B reserved zero.
The append path reached 40 chunks just before compaction and 10
after it. A held 40,426,752 unused bytes at the 33-Event compaction
boundary and 40,429,056 after the next single Event. B held zero
unused bytes both at that boundary and after every append. Its
RSS grew 64 KiB while the additional Events and chunk handles were
retained. These
slot sizes are logical Event-array capacity; the process-level
measurements above account for actual resident memory.

### Reads

| Measure | A1 | A2 | A/A width | A3 → B1 | A4 → B2 |
| --- | ---: | ---: | ---: | ---: | ---: |
| First read, ms | 64.96 | 53.97 | 10.99 | 53.02 → 47.85 | 53.56 → 50.07 |
| Warm p50, ms | 1.279 | 0.837 | 0.441 | 0.776 → 0.795 | 0.815 → 0.856 |
| Warm p95, ms | 3.807 | 2.278 | 1.529 | 2.103 → 2.364 | 2.379 → 2.079 |

All read-time differences are inside their A/A widths. Direction and
size of the latency effect are indeterminate. Each sample has one
first read and 18 warm reads. The p95 is descriptive at that sample
size. The combined digest of all 60 read responses per leg is
`50d382b21664a66f9bc792d3670abb98273dcfe47e5d9f5d2c97dd579db99953`
in all six legs, including the append sequence. The PostgreSQL count
matched 80,034 at the end of every leg.

## Decision

Recommend integrating the two exact reservations. Both paired
memory reductions exceed the A/A widths, appended capacity stays
exact, and the read trial did not distinguish a latency change.
Decision status stays on hold pending integration. The benchmark
overlays are confined to the fixture. The cache limit and SQL
queries are unchanged.

## Verification

The storage source diff adds 14 lines and removes seven, including
the existing compaction regression. The production changes add six
lines and remove five. The focused writer-history suite passed four
tests with three ignored. Two ignored PostgreSQL 19 tests were rerun
individually on fresh disposable databases and passed. The nine-Team
writer case reported zero decoded history rows on the fully warm pass
and one row per Team after an append. Clippy for all storage targets
and workspace formatting passed. See [verification output](exact-history-capacity/verification.txt).

## Revisit conditions

Repeat with representative Event mixtures, the deployed glibc version,
and real read/write concurrency if deployment residency or latency
is the decision metric. Capture matched A/A before any further
comparison and preserve response and Event-count checks.

## Originals

Use the [build wrapper](exact-history-capacity/build.sh) for each arm
on the pinned tree with `AZAMI_TRIAL_TARGET` and `AZAMI_TRIAL_BIN`
set to disposable paths. The overlay is restored when the build
ends. Run `cargo xtask experiment exact-history-capacity PG_BIN BASELINE CANDIDATE OUTPUT`
with the local PostgreSQL 19 bin directory, the two binaries, and an
output directory. Use `--legs A1,A2` first, followed by
`--legs A3,B1,B2,A4` with a separate output directory. The
[manifest](exact-history-capacity/SHA256SUMS) covers the fixture
sources and numeric originals. The previous runner and its manifest
entry are available at `144ef2ec5`.
