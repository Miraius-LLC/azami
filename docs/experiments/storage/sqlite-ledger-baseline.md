# SQLite ledger append and replay baseline

## Question and criteria

Individual writes may pay a transaction durability cost on every append.
Rebuilding a Run may also cost more to read and decode from SQLite than to
apply events already in memory. Keep order, event identity, durability,
and reconstructed state intact. Prefer retired user-mode instructions
for in-memory CPU work and elapsed time for storage waits.

Investigate a candidate when it plausibly saves at least 10% at the same
workload and exceeds A/A variation. Retain the output checks, and compare
a changed implementation by alternating baseline and candidate in a
paired A/B experiment. The runs below measure baseline workloads.

## Conditions

Both series used source baseline `98f5b9d3595d09d77410770a9ee5e25ea8261c48`,
Rust 1.100.1, debug executables, a shared AMD Ryzen 9 9955HX x86-64 machine
running Linux 7.3.6-3-cachyos, and file-backed SQLite on an ext-family
filesystem. Series A reused debug artifacts from the source-equivalent
revision `1e302cb4f561f7c27f3157a07f4b89bce32b403a`. Series B built with
debug information disabled at the source baseline. Neither series covers
PostgreSQL or production throughput.

The synthetic histories used the typed ledger adapter and unique event IDs.
Series A used two-CPU affinity and recorded one-minute load as high as
133.5 in the storage samples. Series B used default affinity with one
operation stream at a time. Its fixture starts a Run, seats two Members,
then issues distinct Assignments. Writes are sequential and the fixture
validates ordered event equality and equivalent reconstructed Run state.

For Series A the append sample unit is an individual event. For Series B
the unit is a batch mean, computed as total append time divided by events
in the batch. A batch mean smooths tail behavior and must not be compared
directly with an individual-append percentile. Series A also measures
storage read plus replay together. Series B times query and decode
separately from in-memory replay. Nearest-rank p95 and p99 values are
descriptive for these small samples.

## Results

### Series A

| Operation | Events per batch | Timed samples | Wall p50 / p95 / p99 per event | Median user instructions per event |
| --- | ---: | ---: | ---: | ---: |
| Append | 8 | 32 | 127 / 931 / 1,948 ms | 730,432 |
| Append | 16 | 64 | 211 / 1,135 / 9,465 ms | 491,663 |
| Pure replay | 100 | 48 | 1.91 / 40.12 / 76.40 µs | 22,999 |
| Pure replay | 1,000 | 48 | 6.74 / 14.91 / 22.92 µs | 22,567 |
| Read plus replay | 100 | 48 | 122.72 / 439.99 / 519.60 µs | 128,068 |
| Read plus replay | 1,000 | 48 | 72.09 / 206.42 / 230.62 µs | 120,748 |

Adjacent append batch-median differences were 161 and 15 ms for the
8-event fixture and 33 and 623 ms for the 16-event fixture. At
1,000 events, A/A differences were 8.93 and 0.47 µs for pure replay
and 85.89 and 64.92 µs for read plus replay. The instructions
include process and fixture overhead and cover the full counter
interval. A separate 12-append trace counted 48 `fsync` calls. The call
count does not attribute elapsed time to sync. A 1,000-event trial was
stopped during heavy interference and is excluded from the comparison.

### Series B

| Operation | Events per batch | Timed samples | Wall p50 / p95 / p99 per event |
| --- | ---: | ---: | ---: |
| Append | 1 | 6 batches | 84.25 / 99.45 / 99.45 ms |
| Append | 10 | 6 batches | 93.18 / 106.47 / 106.47 ms |
| Append | 100 | 6 batches | 99.68 / 143.10 / 143.10 ms |
| Read and decode | 100 | 24 reads | 70.00 / 119.98 / 294.12 µs |
| Pure replay | 100 | 24 replays | 3.17 / 20.70 / 21.62 µs |
| Read plus replay | 100 | 24 pairs | 76.46 / 123.02 / 297.63 µs |

The 100-event append A/A differences between adjacent batch averages were
21.35, 30.32, and 15.89 ms per event. Both 1,000-event database trials
reached their 60 s process cap, so no append or storage-read percentile
is available for that size. The cap includes fixture setup and writes.
Two earlier setup attempts were excluded before valid timing began, one
for an artifact-linking error and one for an invalid fixture.

| Pure replay workload | PMU runs | Replays per run | User instructions/event p50 / p95 / p99 | Observed range |
| --- | ---: | ---: | ---: | ---: |
| 100 events | 6 | 500 | 13,667.35 / 13,669.49 / 13,669.49 | 13,666.03–13,669.49 |
| 1,000 events | 6 | 500 | 14,718.44 / 14,719.96 / 14,719.96 | 14,717.27–14,719.96 |

The PMU measures `instructions:u` across each process with 100% reported
coverage. It includes fixture setup once per 500 replays and uses
`black_box` on the inputs and results. Alternating the two sizes yielded
small within-size instruction ranges. At 100 events the observed read
and decode time exceeds pure replay in Series B. The combined cost is
comparable in purpose to Series A, with different fixtures, affinity and
load. Absolute wall tails differ and are unsuitable as production bounds.

## Command transaction follow-up

The initial ledger baselines above wrote events without command IDs. That
path still commits individual events. To compare the command change, use
its immediate parent, `3523ff810691f440b15ca69623ddcdb660dc94c2`, and the
implementation, `19dc2f6d17775beff38ac92263df47391623fa54`. Use the
Series B synthetic history and test the event-only path, one event per
command, and four events per command. Four is an experimental batch size.
It does not establish how many events an application command emits.
Before the change, each event is appended individually, using the same
command IDs as its paired workload. After the change, each command uses
one transaction for its events and result. Both sides verify sequence
order, complete persisted history, and the reconstructed Run state.
The new command path also checks the final returned projection.

Use file-backed SQLite with unchanged journal and synchronous settings,
one writer, separate debug builds without debug information, Rust 1.100.1,
and the same shared Ryzen 9 9955HX host and Linux 7.3.6-3-cachyos kernel.
Warm up each executable, then alternate the order of the revisions within
each paired workload. Each timed run gets a fresh database. Migration and
connection times are recorded separately from append. The 60 s process cap
includes setup and verification, matching the earlier 1,000-event trials.
The first build attempt shared a target directory and failed before
collecting samples. The runs below use separate build targets.

### Append time at 100 events

Each row compares four completed batches per revision. Values are nearest-rank
p50/p95/p99 of batch mean milliseconds per event. At this sample size the
p95 and p99 are the maximum observed batch mean.

| Workload | Before p50 / p95 / p99 | After p50 / p95 / p99 | Paired median change (after minus before) |
| --- | ---: | ---: | ---: |
| No command ID | 59.09 / 64.50 / 64.50 | 66.81 / 81.82 / 81.82 | +12.26 ms/event |
| One event per command | 54.44 / 82.68 / 82.68 | 77.15 / 184.13 / 184.13 | +15.94 ms/event |
| Four events per command | 180.91 / 219.17 / 219.17 | 28.44 / 98.63 / 98.63 | -114.11 ms/event |

Four-event commands were faster in all four pairs. The largest difference
between adjacent before-side repeats at that setting was 146.74 ms/event,
greater than the median paired reduction. The no-command control, which
does not execute the new command path, also slowed down in all four pairs.
One-minute host load at the start of these runs ranged from 72.1 to 92.0.
The 100-event wall results show the observed direction and spread.
They do not establish the size of a reproducible wall-time improvement.

### Append time at 1,000 events

Each condition ran twice per revision. The process reports progress after
each 100 committed events. The counts below are the last reported milestones
and may be below the actual number committed when the process was stopped.
Only completed trials contribute to elapsed-time summaries.

| Workload | Before the change | After the change |
| --- | --- | --- |
| No command ID | 0/2 completed. Last reported 600 and 200 events | 0/2 completed. Last reported 200 and 300 events |
| One event per command | 0/2 completed. Last reported 400 and 300 events | 0/2 completed. Last reported 400 and 200 events |
| Four events per command | 0/2 completed. Last reported 500 events in both trials | 2/2 completed. Append phase took 46.84 s and 48.96 s |

For the completed four-event batches, the batch mean p50/p95/p99 was
46.84/48.96/48.96 ms per event. The sample count is two. In those batches,
the post-append read and decode p50 was 40.78 µs/event and pure replay was
5.30 µs/event. The 1-minute loads at the start of the two completed runs
were 85.3 and 86.2, compared with 113.2 and 83.6 for the two paired
before runs. Completion within the same cap is an observed result.
A paired speedup ratio cannot be estimated from censored before trials.

### Synchronization and remaining work

Trace 12 appends twice per revision and workload with `strace -f -c -w`.
Migrate the database in a separate process before tracing. Count
`fsync` and `fdatasync` across the append process and its threads. No
`fdatasync` calls were recorded.

| Workload | Before fsync calls per trace | After fsync calls per trace |
| --- | ---: | ---: |
| No command ID | 48, 48 | 48, 48 |
| One event per command | 48, 48 | 48, 48 |
| Four events per command | 48, 48 | 12, 12 |

The four-event workload reduced sync calls by 75%, from four per event
to one per event averaged across the batch. With one event per command,
sync calls remain four per event. Summed traced sync wall time for the
four-event workload was 1.20–1.34 s before and 0.25–0.69 s after.
For single-event commands it ranged from 0.84–1.36 s before to
5.89–11.36 s after with the same number of calls. These were separate
traced trials on a busy host. The syscall duration includes scheduling
and tracing effects.

The command transaction still holds the write lock while it checks
command identity, reads and decodes the history, replays it, writes the
events and result row, and commits. At 100 events, one separate read and
decode after the write loop took a median of 86.79 µs/event for the new
single-event command workload, followed by 3.08 µs/event for pure replay.
Those are component proxies. They do not partition the append interval
or include its lock acquisition, result writes, or repeated reads.
Because the command path reconstructs the full history at each command,
that validation can grow with both history length and command count.
SQLite configuration remains a separate question.

## Series C: WAL with full synchronization

### Conditions and decision rule

Compare the current command transaction implementation at
`98a83cd93911f077aa21b50843ea8e887f480b73` with a candidate on the same
revision. The candidate enables WAL for writable database files and
sets `synchronous=FULL` on every connection. Keep the event fixture,
transaction boundary, SQLite version, and single-writer workload fixed.
Use the same development-profile builds, without debug information, on
an AMD Ryzen 9 9955HX with x86-64 Linux 7.3.6-3-cachyos and Rust 1.100.1.
The two builds use separate compilation targets. Use fresh files and
alternate the A/B order. The earlier event-only measurements are context.
This comparison uses the command path on both sides.

Before collecting A/B data, measure pairs of the unchanged implementation
at 100 and 1,000 events with one and four events per command. Freeze the
largest absolute difference between completed A/A pairs for each workload.
The predeclared gate requires the four-event command workload's median
paired improvement to exceed that width at both sizes, with at least two
complete pairs per size. The comparable single-event workload must avoid
a regression beyond its measured width. Preserve durable commit behavior
and verify exact event order and reconstructed state. Where no pairs
complete, the A/A width is unavailable.

Measure batch mean append wall time with a 60-second cap per trial, including
setup and verification. Measure user-mode retired instructions with
`perf stat -e instructions:u` across the process, including setup and
verification. Trace sync calls separately for two 12-event runs per
configuration and grouping, with schema setup outside the trace.

### Series C results

A is the existing rollback-journal configuration. B is WAL with full
synchronization. The workload uses one writer. One-minute host load at
sample start ranged from 19.53 to 71.03. The p95 and p99
shown here are sample maxima. The instruction counts cover the full
process and are normalized by committed events for completed runs. All
reported counters had 100% coverage.

| Events | Events per command | Configuration | Completed / attempted | Append ms/event p50 / p95 / p99 | User instructions/event p50 / p95 / p99 |
| ---: | ---: | --- | ---: | ---: | ---: |
| 100 | 1 | A | 4/4 | 29.66 / 48.35 / 48.35 | 6,969,471 / 6,971,219 / 6,971,219 |
| 100 | 1 | B | 4/4 | 10.59 / 11.29 / 11.29 | 7,051,539 / 7,053,140 / 7,053,140 |
| 100 | 4 | A | 4/4 | 7.26 / 9.40 / 9.40 | 2,319,035 / 2,320,174 / 2,320,174 |
| 100 | 4 | B | 4/4 | 2.71 / 3.18 / 3.18 | 2,338,369 / 2,339,989 / 2,339,989 |
| 1,000 | 1 | A | 0/2 | Unavailable | Unavailable |
| 1,000 | 1 | B | 0/2 | Unavailable | Unavailable |
| 1,000 | 4 | A | 2/2 | 22.42 / 33.83 / 33.83 | 14,636,013 / 14,642,525 / 14,642,525 |
| 1,000 | 4 | B | 2/2 | 12.26 / 14.67 / 14.67 | 14,661,745 / 14,678,352 / 14,678,352 |

| Events | Events per command | Completed A/A pairs | Frozen A/A width (ms/event) | Paired median saving (ms/event) |
| ---: | ---: | ---: | ---: | ---: |
| 100 | 1 | 4 | 15.35 | 20.86 |
| 100 | 4 | 4 | 172.66 | 4.99 |
| 1,000 | 1 | 0 | Unavailable | Unavailable |
| 1,000 | 4 | 2 | 0.44 | 14.66 |

For 1,000 events with one event per command, A reached the cap in
2/2 A/B trials and B in 2/2. There was no usable
paired result for this workload. Three of the four A/A trials at that
setting also reached the cap. Keep those trials in the counts and omit
them from elapsed-time percentiles. Host load shifted during the
comparison, so these data do not establish quiet-host latency or a
production speedup.

| Events per command | A fsync calls per 12 events | B fsync calls per 12 events |
| ---: | ---: | ---: |
| 1 | 48, 48 | 14, 14 |
| 4 | 12, 12 | 5, 5 |

Neither mode produced a `fdatasync` call in these traces. The call count
includes opening and closing the database and is not a count of delays
solely inside commits. With four events per command, traced sync wall
time for all 12 events was 79–82 ms in A and 30–32 ms in B. The timed
1,000-event batches retired about 14.6 million user instructions per
event under both modes. Fewer synchronization calls and similar CPU
work are consistent with lower I/O wait in this run. The measurements
do not isolate filesystem wait from scheduler delay or assign all
remaining time to specific functions.

### Durability checks and decision

The candidate converted an existing writable database from DELETE to
WAL, retained its data, and reported FULL on two connections. Both
configurations recovered the same events and original command result
after a process was killed following commit. The candidate's storage
suite passed 18 tests, with one PostgreSQL test ignored. These checks
cover settings and process recovery. No hardware power loss was
simulated. SQLite documents [WAL with FULL synchronization](https://sqlite.org/pragma.html#pragma_synchronous)
as durable when the filesystem and device honor sync requests.

Decline this candidate for v0.0.1. The 1,000-event four-event-command
result exceeded its frozen A/A width, while the 100-event result did
not. Four-event command time decreased in all four 100-event pairs,
but the observed median difference was smaller than the prespecified
noise bound. Keep the current SQLite configuration. The data support a
quieter repeat with fresh A/A measurements if this is revisited.

Evidence SHA-256 for the structured trial output:
`80755cb828145a0af4977b6ea6f794075ad648c286e81141f1cd792f3965e3d8`.

## Decisions and follow-up

- **Adopt one transaction for a command's events and result.** The
  implementation is in `19dc2f6`. Its idempotency and recovery tests
  cover replaying a command after reopen and rejecting changed intent.
  The synthetic multi-event workload reduced sync calls. The
  single-event workload retained the same sync count.
  [Command transaction](../../../packages/storage/src/ledger.rs#L244)
- **Decline WAL with full synchronization for this release.** The command
  transaction continues to use SQLite's existing settings. In this comparison,
  WAL reduced sync calls and elapsed time, but the four-event result at
  100 events stayed within the frozen A/A width.
  [WAL decision record](../decisions/sqlite-wal-full.md)
- **Hold incremental reconstruction.** At 1,000 events Series A measured
  about 98,200 more user instructions per event for read plus replay than
  pure replay. Series B measured the same direction in elapsed time at
  100 events. A checkpoint could avoid some repeated read and decode work
  when frequently rebuilding large histories. The event count avoided
  and the deployment frequency are unknown. A checkpoint design is
  high effort. Measure rebuild frequency and prove equivalence first.
  [Read and decode](../../../packages/storage/src/ledger.rs#L408)
  [In-memory replay](../../../domain/formation/src/run.rs#L224)

The repository already indexes `(run_id, sequence)`. Changes to query
shape or indexing need a query-plan profile before being proposed.
[SQLite ledger schema](../../../packages/storage/tests/fixtures/pre-baseline/sqlite/0002_ledger_events.sql#L19)
