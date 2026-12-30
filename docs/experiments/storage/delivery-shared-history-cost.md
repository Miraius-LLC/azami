+++
date = "2026-12-28"
topic = "storage"
trial_kind = "diagnosis"
title = "Measure shared history in delivery sweeps and foreground reads"
status = "Adopted"
reason = "Ungated shared histories shortened the four-Node cold sweeps and reduced peak RSS. Warm PostgreSQL Task list median rose about 2 ms on both routes while p95 fell."
+++

# Shared history in delivery sweeps and foreground reads

## Preregistration

Continue the [terminal page trial](delivery-terminal-page-cost.md). Compare
`e6013402c` and `12ca619bd`, with separate optimized test build targets.
Reuse the original synthetic Event generator, 32-registration pages,
30,000-Event Team, and the two-Team spread and clustered sweeps. Keep the
new history cache warm across repeated requests in a process. For cold
samples, start with an empty committed history cache outside the timed
request. Compare ordered candidates and cursors. Count full history reads
separately from suffix queries, and separately count decoded and returned
rows. Collect PostgreSQL plan visits and buffers outside timed samples.

Use 32 alternating A/A and A/B pairs for page timings where practicable.
Retain per-call samples. Report cold and warm p50 and nearest-rank p95.
For the full-sweep cohorts, compare one cold and at least two later
sweeps and repeat the spread case with eight valid Events appended to
each Team between completed sweeps. Compare cache weight on the two Teams before foreground reads
can independently populate it.

For contention, run four subscriber loops, each invoking the three
Storage discovery methods about once per second, on separate connections
within one Storage instance. Drive the same Storage history entry
points used by foreground Task list, Task wait, and Team show. Start
each cold repetition from a fresh cache and cover both large Teams.
Measure foreground wall time from request start to snapshot result,
with the pool and database already available. Take cold and warm
p50, p95, and maximum, with direct loopback and approximately 2 ms
additional RTT from a disposable TCP relay. Compare paired order and
verify foreground results. Record the calibrated relay RTT and the
extent of live Server stack coverage.

An amendment during setup adds a third foreground arm with the replay
slot correction. Keep the baseline and the original shared-history arm
as measured controls. Use the same direct and delayed foreground
cohorts in the correction comparison. Keep page, sweep and retention
results on the original shared-history revision and express retained
weight in bytes and as a fraction of the 512 MiB policy budget.

A second amendment changes the final foreground candidate to the
revision that runs scans without taking the shared replay permits.
Preserve already queued measurements of the single-scan revision as
intermediate evidence. The final comparison uses the baseline, original
shared-history revision and new candidate. Page, sweep and retention
comparisons continue to use the original shared-history revision.

The final foreground candidate is
`32ca478814a4acf7b5ee477bd8774e6b8d5e6482`. Use one matched pair
per route for this revision so the short blocks can alternate with
other verification. Run baseline first on direct TCP and the candidate
first through the relay. In a separate cold test,
start four actual Node cursor sweeps together against two active Teams
of 16,691 and 13,493 Events. Keep the registration totals the same
and distribute work across four valid seats. Measure completion of
all four cursor sweeps, count simultaneously executing full domain
replays, and capture the fixture process's peak RSS. Compare the
baseline and final revision under direct PostgreSQL and SQLite.
The cold rounds also run a read probe and a write probe against the
same Storage pool. Keep PostgreSQL's maximum at its default of ten
connections.

Run independent cohorts serially through the heavy-check wrapper with
about one minute of work per measurement command. Use PostgreSQL 19
with SCRAM and the bundled SQLite. Hold host, fixture and cache state
constant within a pair. Treat output errors, timing errors and
unfinished cohort runs as invalid and retain their status. Flag point
regressions and interpret repeated timing against A/A spread. The final
amendment stops additional intermediate page measurements after four
completed PostgreSQL cases and limits the SQLite cold four-Node check
to one matched pair.

## Conditions

The primary comparison uses baseline
`e6013402c59cd669f01d6db4aec118197e040f7e` and ungated candidate
`32ca478814a4acf7b5ee477bd8774e6b8d5e6482`. The intermediate
shared-history revision `12ca619bdecae3b0380892277f198f60b11cdd6e`
supplies the page, sweep and retention measurements. The single-scan
intermediate comparison uses `a626a681b13ef5aa803ec638c762fbebf3bf79f8`.
The adopted implementation `675b98102b567f3dcc86dc1f25deeab1da2e37ba`
renames a method and updates wording relative to the measured candidate.
All clients
ran on the same Apple M1 Max macOS host. PostgreSQL 19.0 used SCRAM in
an isolated two-vCPU ARM64 Linux VM with autovacuum off. SQLite used the
bundled engine and a fresh local database for each cohort. The host was
shared. Samples record warm database pages even when the committed
history cache is deliberately cold.

The baseline runs delivery scans outside the replay admission gate and
restores their histories within the scan. The shared-history revision
uses the two common replay permits for both foreground reads and scans.
The correction adds a single scan permit ahead of that gate. A scan
retains its permits through its transaction or any started replay,
leaving capacity for foreground admission when scans are queued.
The ungated correction keeps that shared cache path and executes
delivery replays without taking a foreground permit.

The page and sweep workload uses the preceding fixture's generation,
cursor loop, digest check, and method timer. Test probes count each
full-range history query and each Ledger Event row returned by history
queries. The existing counters count decoded Events after skipping
the empty-payload prefix boundary. A cold page sample clears committed
prefixes outside the measured request. Warm samples keep one Storage
instance per arm and use the first method call to prime its history.
Sweep retention is the existing cache's Event weight estimate and entry
count, measured after each pass before unrelated foreground reads.

For foreground measurements, four independent subscription loops share
a synthetic enrolled Node. Each calls deferred, cancellation and Message
notice discovery on its normal Storage entry point. They share the pool
and two replay slots with the reads. The contention fixture starts from
the spread sweep and adds 74 pending cancellation notices and two Message
notices, across the two active Teams. This keeps the notice discovery
paths active. The foreground calls use the regular authorized Storage
history entry points for Task listing, the database-read iteration of
Task waiting, and Team status. They exercise pool and replay admission
with a Task list projection and a bounded wait probe. The boundary of
the measurement is the Storage caller, following pre-established live
authorization. A cold batch resets the history cache, starts the four
scans, then starts both Teams' foreground reads after 2 ms. The warm
run issues foreground batches at a nominal 113 ms cadence during
12 one-second scan cycles. Cold state here represents the replay cache
after a Server restart, with warm database pages and connections. CLI
process startup, HTTP transport, renderer output, and the long-poll
hold interval fall outside the timed read.

The Storage driver multiplexes each arm on one Tokio async executor.
The shared-history revisions use their normal blocking replay pool.
The baseline's inline replay can occupy the async executor, so its
foreground tails apply to this runtime and workload. The comparison
between the two shared-history revisions holds the runtime and replay
execution model constant.

The disposable TCP relay delays PostgreSQL-to-client chunks by 2 ms
without waiting serially between chunks. Each worker checks its own
effective RTT with 16 timed `SELECT 1` exchanges. Direct TCP and the relay
use the same isolated PostgreSQL instance and authentication.

The [fixture overlay](fixtures/shared-delivery-history/) extends the
preceding trial's `trial.rs`. Copy that file into the target revision
as `packages/storage/src/ledger/terminal_page_trial.rs`, apply
`worker-overlay.patch` to the copy, and copy `shared_trial.rs` beside
it. Append `include!("terminal_page_trial.rs");` to
`packages/storage/src/ledger/delivery_scan_tests.rs` and apply
`history-fetch-probe.patch` with `git apply` in the
disposable build checkout. Build with
`cargo test --locked --release -p azami-storage --lib --no-run`.
Point `TRIAL_CANDIDATE` to the absolute candidate test executable.
Run the baseline test executable with the exact test name beneath
`ledger::delivery_scan_tests::terminal_page_trial`, plus
`--exact --ignored --nocapture`. Use a separate invocation per row
of the following input matrix.

| Test | Environment variables |
| --- | --- |
| `shared_pages` | `TRIAL_BACKEND=sqlite` or `postgres`, and `TRIAL_CASE=closed`, `open`, `successor`, `mixed`, `received`, or `undelivered` |
| `shared_sweeps` | Both backends, with `TRIAL_LAYOUT=spread`, `clustered`, or `growth` |
| `shared_foreground` | PostgreSQL with `TRIAL_ROUTE=direct` or `relay`. Original shared-history measurements used both orders per route and one SQLite direct pair. Ungated measurements used `TRIAL_ORDER=forward` for direct and `reverse` for relay. |

Use the repository's disposable PostgreSQL fixture variables for
`TRIAL_BACKEND=postgres`. The runner uses only this database URL and
temporary SQLite files.

For the correction's additional cold full-sweep timing, copy
`cold_round.rs` beside the overlay and append `include!("cold_round.rs");`
to `shared_trial.rs` in that build checkout. Run the correction executable
with the exact `shared_cold_round` test name and set
`TRIAL_BASELINE_WORKER` and `TRIAL_SHARED_WORKER` to the other measured
executables. Use both PostgreSQL routes and direct SQLite. This test
follows one deferred cursor from a cold cache through its final empty
page on each arm. The foreground journal separately records the first
cycle of all four cold subscription loops with foreground reads active.

The final cold round uses [`four_node_cold.rs`](fixtures/shared-delivery-history/four_node_cold.rs)
instead of `cold_round.rs` in the two dedicated cold test builds.
Append `include!("four_node_cold.rs");` to the copied
`shared_trial.rs`. For those builds, use the corresponding
`four-node-baseline-probe.patch` or `four-node-ungated-probe.patch`
in place of the page probe patch. Run the instrumented baseline
executable's `cold_four_node_round` test, with that executable in
`TRIAL_BASELINE_WORKER`, the ungated executable in `TRIAL_COLD_CANDIDATE`,
direct `TRIAL_BACKEND=postgres` or `sqlite`, and
`TRIAL_ORDER=forward` or `reverse`. The baseline driver seeds the
database before starting each measurement process. Both cold workers
use the final source for the four-Node fixture. The
`ungated-foreground-delta.patch` instead reconstructs the earlier
ungated executable used for the foreground route comparisons, which
preceded the pool probes and first-page seed verification. Every cold
process starts
with an empty history cache and four Tokio worker threads. It records
the maximum number of full `Run::replay` calls executing at once,
excluding SQL and decoding before the domain replay. macOS
`/usr/bin/time -l` records peak RSS for the whole measurement process,
including its allocator, database client and temporary replay data.

The read and write probes acquire a connection directly from the same
pool as the four scan loops, nominally every 10 ms per probe. The read
executes one indexed Ledger lookup. The write inserts one row into a
disposable probe table outside the Ledger so it leaves the scan workload
identical across arms. The acquisition timer stops before SQL execution.
It includes scheduler delay and any new connection setup. The samples
flag whether the pool was at capacity with zero idle connections at
the start of acquisition. No connection limit is raised to run the probes.

The first four-Node setup stopped before timing because the fixture
gave each seating Event a separate command ID. The successful
comparisons use one command ID per Team's seating envelope. The
failed setup remains in the journal.

## Results

Queue wait was outside the timed work. The wrapper serialized the
experiment and shared verification jobs, and the host's other load was
not controlled. The raw journals include the host load snapshots
available at admission.

### Completed PostgreSQL single pages

Each timing cell shows p50 / p95 in milliseconds. Each cohort used
32 alternating A/A pairs and 32 A/B pairs per cache state. The last
column gives the p95 absolute A/A difference for cold / warm calls.
Cancellation discovery returned no candidates on these four fixtures.

| Page | Method | Cold before → after (ms) | Warm before → after (ms) | Cold / warm A/A p95 difference (ms) |
| --- | --- | ---: | ---: | ---: |
| closed | deferred | 90.17 / 158.48 → 91.67 / 152.64 | 78.71 / 83.80 → 2.18 / 2.61 | 106.46 / 8.48 |
| closed | cancellation | 6.68 / 8.11 → 6.77 / 7.91 | 6.92 / 8.08 → 7.26 / 8.62 | 2.16 / 1.90 |
| open | deferred | 92.15 / 98.93 → 91.50 / 97.10 | 91.69 / 94.76 → 14.69 / 15.88 | 6.88 / 9.19 |
| open | cancellation | 7.52 / 9.12 → 7.37 / 8.87 | 6.58 / 7.94 → 6.78 / 8.21 | 2.54 / 2.16 |
| successor | deferred | 78.88 / 82.15 → 77.40 / 80.62 | 78.52 / 84.47 → 1.89 / 2.52 | 7.64 / 4.83 |
| successor | cancellation | 6.50 / 8.06 → 6.27 / 7.61 | 6.39 / 7.59 → 6.56 / 7.54 | 1.63 / 1.61 |
| mixed | deferred | 77.10 / 80.14 → 77.60 / 85.68 | 77.84 / 80.32 → 1.64 / 2.12 | 22.63 / 9.91 |
| mixed | cancellation | 7.02 / 8.38 → 6.72 / 8.24 | 6.59 / 8.79 → 6.84 / 8.77 | 1.85 / 2.00 |

For deferred discovery in every completed cohort, baseline and cold
shared-history calls restored one history, decoded 30,000 Events and
returned 30,032 Ledger Event rows. Warm shared-history calls restored
zero full histories, decoded zero Events and returned 33 Ledger Event
rows, including one suffix boundary. Cancellation controls restored,
decoded and returned zero.

PostgreSQL plans report Event visits as actual qualifying and filtered
rows multiplied by loops. The table sums visits and shared buffer hits
across the Event queries for one call. All measured shared read blocks
were zero. The open-page peer query returned one non-Event row and hit
two additional shared blocks on both arms. Its cost appears in wall
time. The full-history and suffix plans were explained separately from
timed calls.

| Page | Deferred baseline or shared cold visits / hits | Deferred shared warm visits / hits | Cancellation visits / hits, both arms |
| --- | ---: | ---: | ---: |
| Closed | 60,000 / 2,810 | 30,002 / 1,372 | 30,000 / 1,362 |
| Open | 60,000 / 2,812 | 30,002 / 1,373 | 30,000 / 1,363 |
| Successor | 30,094 / 1,452 | 96 / 14 | 30,000 / 1,364 |
| Mixed | 60,000 / 2,810 | 30,002 / 1,372 | 30,000 / 1,362 |

The cold deferred p95 for the mixed page rose from 80.14 to 85.68 ms.
The warm closed-page cancellation p95 rose from 8.08 to 8.62 ms.
The median increases in these four cohorts were within the paired A/A
spread. The warm deferred row savings also held when all registrations
were successors. The PostgreSQL received and undelivered cancellation
fixtures and the six SQLite page fixtures were dropped when the decision
moved to the ungated revision. The queued PostgreSQL received cohort
stopped while waiting for admission and produced no samples.

### Foreground before the slot correction

Per-request milliseconds, reported as median / p95 / maximum. The
PostgreSQL results combine both arm orders. SQLite uses one paired
run. Cold samples cover both Teams across twelve cache resets per run.
Warm sample counts vary with admission and wall time. The direct
PostgreSQL calibration median was 0.41 ms at baseline and 0.50 ms
with shared histories. The relay medians were 3.90 and 3.02 ms.

| Backend and route | Cache | Read | Baseline → shared (ms) | Samples before → after |
| --- | --- | --- | ---: | ---: |
| postgres direct | cold | list | 319.42 / 468.69 / 542.20 → 105.92 / 141.09 / 156.28 | 48 → 48 |
| postgres direct | cold | wait | 330.90 / 482.65 / 484.26 → 109.89 / 153.26 / 159.01 | 48 → 48 |
| postgres direct | cold | show | 394.00 / 476.76 / 525.54 → 112.74 / 145.91 / 163.63 | 48 → 48 |
| postgres direct | warm | list | 8.12 / 195.55 / 284.40 → 10.82 / 27.52 / 39.28 | 374 → 432 |
| postgres direct | warm | wait | 10.12 / 208.36 / 404.41 → 12.67 / 29.90 / 42.66 | 374 → 432 |
| postgres direct | warm | show | 12.16 / 248.74 / 500.43 → 15.72 / 31.53 / 43.98 | 374 → 432 |
| postgres relay | cold | list | 349.59 / 484.46 / 612.84 → 177.49 / 273.08 / 388.08 | 48 → 48 |
| postgres relay | cold | wait | 369.52 / 506.31 / 619.82 → 183.40 / 281.35 / 402.81 | 48 → 48 |
| postgres relay | cold | show | 472.06 / 529.06 / 641.74 → 197.78 / 296.06 / 409.63 | 48 → 48 |
| postgres relay | warm | list | 34.65 / 232.90 / 282.95 → 41.87 / 103.56 / 151.18 | 338 → 420 |
| postgres relay | warm | wait | 48.58 / 279.87 / 491.55 → 57.96 / 123.30 / 174.88 | 338 → 420 |
| postgres relay | warm | show | 62.69 / 309.28 / 506.73 → 70.03 / 136.04 / 182.17 | 338 → 420 |
| sqlite direct | cold | list | 734.60 / 1047.71 / 1059.09 → 286.52 / 301.03 / 301.73 | 24 → 24 |
| sqlite direct | cold | wait | 784.05 / 1087.48 / 1104.79 → 286.71 / 301.34 / 305.30 | 24 → 24 |
| sqlite direct | cold | show | 757.80 / 1087.19 / 1087.48 → 287.04 / 301.50 / 305.45 | 24 → 24 |
| sqlite direct | warm | list | 33.21 / 80.52 / 92.59 → 4.99 / 15.49 / 27.08 | 208 → 216 |
| sqlite direct | warm | wait | 40.76 / 121.32 / 173.08 → 4.37 / 16.69 / 31.14 | 208 → 216 |
| sqlite direct | warm | show | 72.02 / 139.36 / 184.37 → 7.04 / 19.03 / 31.31 | 208 → 216 |

On PostgreSQL the shared-history revision reduced cold latencies and
warm p95 and maximum in these cohorts. Warm medians increased, including
Task list from 8.12 to 10.82 ms on direct TCP and from 34.65 to 41.87 ms
through the relay. The remaining comparisons test the replay admission
change under the same overlap conditions.

### Intermediate single-scan revision

PostgreSQL direct connection, both arm orders. The columns show
median / p95 / maximum per request in milliseconds, with the matched
baseline measured again in this comparison. The single-scan revision
is retained as intermediate evidence.

| Cache | Read | Baseline → single-scan (ms) | Samples before → after |
| --- | --- | ---: | ---: |
| cold | list | 316.80 / 464.50 / 467.87 → 70.76 / 98.42 / 119.38 | 48 → 48 |
| cold | wait | 339.42 / 467.51 / 483.45 → 74.04 / 116.52 / 123.19 | 48 → 48 |
| cold | show | 412.91 / 470.10 / 483.09 → 77.75 / 114.76 / 125.94 | 48 → 48 |
| warm | list | 7.78 / 196.41 / 267.10 → 8.32 / 23.44 / 35.88 | 372 → 430 |
| warm | wait | 9.98 / 220.86 / 436.73 → 10.59 / 26.01 / 40.04 | 372 → 430 |
| warm | show | 11.93 / 245.90 / 469.24 → 12.58 / 28.54 / 41.53 | 372 → 430 |

With one scan in the replay gate at a time, the warm direct Task list
median was 8.32 ms, compared with 10.82 ms on the original shared-history
revision and 7.78 ms on this pair's baseline. The warm list p95 was
23.44 ms, compared with 27.52 ms and 196.41 ms, respectively.

The already queued relay-forward pair also finished before additional
single-scan cohorts were stopped. In that pair the Task list warm
median / p95 / maximum moved from 35.02 / 227.21 / 410.50 ms to
38.25 / 76.55 / 92.39 ms. RTT medians were 3.01 and 3.60 ms.
The single-scan measurements are historical controls for the admission
change, separate from the final comparison.

### Foreground with ungated scans

Each cell reports median / p95 / maximum in milliseconds. Each
comparison has its own measured baseline. The shared-history
measurements pool both prior paired orders. The ungated comparison
uses one pair per route. The direct ungated pair calibrated at
0.43 → 0.41 ms median RTT. The relay pair calibrated at
4.00 → 3.62 ms.

| Route | Cache | Read | Baseline → shared | Matched baseline → ungated | Ungated pair samples before → after |
| --- | --- | --- | ---: | ---: | ---: |
| Direct | cold | list | 319.42 / 468.69 / 542.20 → 105.92 / 141.09 / 156.28 | 328.50 / 456.73 / 647.22 → 174.51 / 204.59 / 212.50 | 24 → 24 |
| Direct | cold | wait | 330.90 / 482.65 / 484.26 → 109.89 / 153.26 / 159.01 | 370.81 / 469.23 / 526.31 → 186.62 / 216.11 / 222.73 | 24 → 24 |
| Direct | cold | show | 394.00 / 476.76 / 525.54 → 112.74 / 145.91 / 163.63 | 424.64 / 472.29 / 652.37 → 201.59 / 221.72 / 226.28 | 24 → 24 |
| Direct | warm | list | 8.12 / 195.55 / 284.40 → 10.82 / 27.52 / 39.28 | 8.32 / 195.45 / 259.23 → 10.40 / 23.92 / 32.80 | 190 → 216 |
| Direct | warm | wait | 10.12 / 208.36 / 404.41 → 12.67 / 29.90 / 42.66 | 10.56 / 216.55 / 331.45 → 12.13 / 25.40 / 36.32 | 190 → 216 |
| Direct | warm | show | 12.16 / 248.74 / 500.43 → 15.72 / 31.53 / 43.98 | 12.30 / 249.45 / 423.05 → 14.77 / 28.00 / 37.38 | 190 → 216 |
| Relay | cold | list | 349.59 / 484.46 / 612.84 → 177.49 / 273.08 / 388.08 | 337.56 / 480.98 / 496.59 → 174.03 / 221.47 / 263.89 | 24 → 24 |
| Relay | cold | wait | 369.52 / 506.31 / 619.82 → 183.40 / 281.35 / 402.81 | 373.21 / 507.67 / 508.63 → 169.11 / 242.47 / 279.40 | 24 → 24 |
| Relay | cold | show | 472.06 / 529.06 / 641.74 → 197.78 / 296.06 / 409.63 | 481.95 / 523.61 / 555.83 → 205.14 / 267.34 / 294.28 | 24 → 24 |
| Relay | warm | list | 34.65 / 232.90 / 282.95 → 41.87 / 103.56 / 151.18 | 36.57 / 233.57 / 298.67 → 38.64 / 67.01 / 85.23 | 170 → 214 |
| Relay | warm | wait | 48.58 / 279.87 / 491.55 → 57.96 / 123.30 / 174.88 | 50.11 / 264.57 / 454.08 → 46.59 / 90.03 / 110.10 | 170 → 214 |
| Relay | warm | show | 62.69 / 309.28 / 506.73 → 70.03 / 136.04 / 182.17 | 61.84 / 301.87 / 509.89 → 66.87 / 98.91 / 119.45 | 170 → 214 |

Warm PostgreSQL list median increased from 8.32 to 10.40 ms on direct
TCP and from 36.57 to 38.64 ms through the relay. For the same
cohorts list p95 fell from 195.45 to 23.92 ms and from 233.57 to
67.01 ms. The relay list p95 in the original shared-history arm was
103.56 ms. The ungated cold direct Team show median was 201.59 ms
compared with 112.74 ms in the original shared-history arm and
424.64 ms in the ungated pair's baseline. These are observed timing
differences under the matched workload and the listed sample counts.

Warm nearest-rank p99 for list, wait and show, respectively, was
246.18 → 29.96, 325.17 → 32.53 and 332.53 → 33.18 ms on direct TCP,
and 278.11 → 78.12, 406.60 → 102.83 and 482.55 → 114.88 ms through
the relay. Cold p99 equals the maximum for these 24-sample groups.
Treat these tail estimates as descriptive.

### Four Node cold start

All four cursors reached the final empty page, with 84 calls and
2,501 registrations combined. The first page for each Node contained
both Teams. The peak replay column counts executions of full domain
replay that overlapped. Peak RSS is the entire measurement process,
with database seeding done in the separate driver.

| Cohort | All sweeps elapsed before → after (s) | Total full replays before → after | Peak concurrent full replays before → after | Peak RSS before → after (MiB) |
| --- | ---: | ---: | ---: | ---: |
| PostgreSQL forward | 1.861 → 0.271 | 87 → 8 | 2 → 2 | 428.20 → 158.25 |
| PostgreSQL reverse | 2.222 → 0.256 | 87 → 7 | 2 → 2 | 423.50 → 152.03 |
| SQLite forward | 10.312 → 0.966 | 87 → 8 | 3 → 3 | 453.25 → 178.14 |

Connection acquisition times are milliseconds. An at-capacity start
means the pool reported its configured maximum and zero idle connections
immediately before acquisition. The measured time covers the wait to
obtain a usable connection in SQLx, including scheduling, checking or
opening a connection. It excludes the subsequent SQL execution.

| Cohort | Probe | Samples before → after | p95 before → after (ms) | Max before → after (ms) | At-capacity starts before → after |
| --- | --- | ---: | ---: | ---: | ---: |
| PostgreSQL forward | read | 131 → 19 | 17.13 → 49.91 | 65.84 → 49.91 | 0 → 0 |
| PostgreSQL forward | write | 123 → 18 | 14.69 → 48.04 | 79.01 → 48.04 | 0 → 0 |
| PostgreSQL reverse | read | 122 → 22 | 23.18 → 10.50 | 82.97 → 14.46 | 0 → 0 |
| PostgreSQL reverse | write | 111 → 16 | 26.30 → 51.36 | 99.90 → 51.36 | 0 → 0 |
| SQLite forward | read | 1,030 → 97 | 0.35 → 0.14 | 7.57 → 0.64 | 0 → 0 |
| SQLite forward | write | 1,029 → 97 | 0.38 → 0.58 | 7.57 → 0.73 | 0 → 0 |

The PostgreSQL pool maximum was ten in both arms. The four sweeps
completed with the same cursor digests on both revisions and on both
backends. No probe in these cohorts started at both the pool maximum
and zero idle connections. Shorter candidate sweeps yielded fewer
samples. At these counts, candidate PostgreSQL write p95 was the
maximum in both orders and candidate read p95 was the maximum in the
forward order. The reverse read p95 fell from 23.18 to 10.50 ms.
SQLite has one pair, and its write acquisition p95 rose from 0.38 to
0.58 ms while its maximum fell.

### Completed PostgreSQL full sweeps

Each pass makes 80 calls, including the final empty page. Restores count
full history reads. Returned rows include both Ledger registration
queries and history queries. Warm sweeps retain their visible prefix
and read 157 boundary rows without decoding them.

| Layout | Pass | Full restores before → after | Decoded Events before → after | Event rows returned before → after | Elapsed before → after (ms) |
| --- | --- | ---: | ---: | ---: | ---: |
| Spread | Cold | 157 → 2 | 2,371,043 → 30,184 | 2,373,544 → 32,840 | 5,874.29 → 398.90 |
| Spread | Warm 1 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 5,891.85 → 283.36 |
| Spread | Warm 2 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 5,905.74 → 255.09 |
| Clustered | Cold | 157 → 2 | 2,371,043 → 30,184 | 2,373,544 → 32,840 | 6,018.23 → 329.05 |
| Clustered | Warm 1 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 5,993.75 → 278.52 |
| Clustered | Warm 2 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 5,904.04 → 272.97 |
| Spread with growth | Cold | 157 → 2 | 2,371,043 → 30,184 | 2,373,544 → 32,840 | 6,224.46 → 384.68 |
| Spread with growth | Warm 1 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 5,980.83 → 305.56 |
| Spread with growth | Warm 2, after 16 Events | 157 → 0 | 2,372,299 → 16 | 2,374,800 → 2,674 | 5,964.90 → 195.15 |

Both layouts left two Teams in the shared history cache, at a combined
`event_weight` estimate of 34,738,796 bytes (33.13 MiB or 6.47% of the
512 MiB budget). The baseline delivery-only sweeps retained zero history
entries and zero weight. This measures shared cache accounting in the
two-Team fixture. The same retained entries can serve foreground reads.
The growth pass decoded the eight appended Events per Team and increased
retained weight to 34,758,412 bytes.

### SQLite full sweeps

SQLite matches PostgreSQL's output cursors and row counts in all
three sweep fixtures. Its two cached Teams also weigh
34,738,796 bytes after the cold pass.

| Layout | Pass | Full restores before → after | Decoded Events before → after | Event rows returned before → after | Elapsed before → after (ms) |
| --- | --- | ---: | ---: | ---: | ---: |
| clustered | Cold | 157 → 2 | 2,371,043 → 30,184 | 2,373,544 → 32,840 | 10459.90 → 157.80 |
| clustered | Warm 1 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 10484.42 → 22.27 |
| clustered | Warm 2 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 10435.06 → 22.58 |
| spread | Cold | 157 → 2 | 2,371,043 → 30,184 | 2,373,544 → 32,840 | 10800.35 → 170.92 |
| spread | Warm 1 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 11387.84 → 20.39 |
| spread | Warm 2 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 12216.57 → 25.58 |
| Spread with growth | Cold | 157 → 2 | 2,371,043 → 30,184 | 2,373,544 → 32,840 | 10501.17 → 168.39 |
| Spread with growth | Warm 1 | 157 → 0 | 2,371,043 → 0 | 2,373,544 → 2,658 | 10640.66 → 20.38 |
| Spread with growth | Warm 2, after 16 Events | 157 → 0 | 2,372,299 → 16 | 2,374,800 → 2,674 | 10600.66 → 30.54 |

## Decision

Adopt the ungated shared-history revision. Both PostgreSQL orders
shortened the cold four-Node sweeps by more than sixfold and lowered
peak process RSS, with the peak number of simultaneous full replays
holding at two. The single SQLite pair also finished faster with
lower peak RSS and the same peak of three simultaneous replays.
The candidate PostgreSQL warm Task list median increased by 2.08 ms
directly and 2.07 ms through the relay. Its p95 fell by 171.53 and
166.56 ms respectively. The cold direct Team show median was 201.59 ms
for the adopted shape versus 112.74 ms in the separately paired
original shared-history arm. These foreground effects describe the
measured Storage calls and workload.

The two near-production Team sizes retained 6.47% of the estimated
history budget. This fixture leaves substantial budget after both
Teams are cached. It does not exercise eviction across more Teams or
establish a sustained connection-pool saturation threshold. The pool
observations cover the acquisition probes during these short rounds.

The change shipped to a development Server as `f84a448e1` and `12188409d`. The
[everyday rollout comparison](../server/delivery-scan-rollout-cpu.md) records
Server and database load before and after that deployment.

## Evidence and cleanup

The [fixture and journal directory](fixtures/shared-delivery-history/)
retains the replay overlays, exact paired samples, PostgreSQL plans,
all six full sweeps, and the four-Node journals including the stopped
setup. The [checksums](fixtures/shared-delivery-history/SHA256SUMS)
cover the archived evidence and the interim checksum list. The stopped
page queue and the other omitted page scenarios are recorded above.

All disposable PostgreSQL fixture databases were dropped before
shutdown. The dedicated container was removed and its listener stopped
accepting connections. The isolated VM stopped, the benchmark and relay
processes exited, and the SQLite fixtures closed after each successful
run. The [cleanup log](fixtures/shared-delivery-history/cleanup.txt)
records the checks.
Dedicated build outputs and the experiment checkouts were retained
for reproduction.
