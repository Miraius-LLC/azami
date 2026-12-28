+++
[[trials]]
date = "2026-12-28"
topic = "storage"
trial_kind = "diagnosis"
title = "Measure terminal delivery page filtering on a long active Team"
status = "Declined"
reason = "PostgreSQL median latency rose up to 3.00 times on pages with unresolved work, and a malformed Event could affect healthy Teams sharing a candidate page."
revisit_when = "Repeat the same 30,000-Event pages and both 2,501-registration sweeps. Keep unresolved-page medians within the larger of 5 percent and the p95 A/A paired difference, and verify that each unreadable Team leaves healthy candidates and cursor progression intact."

[[trials]]
date = "2026-12-28"
topic = "storage"
trial_kind = "diagnosis"
title = "Stop the delivery page trial with duplicate executable digests"
status = "Stopped"
reason = "The shared Cargo target supplied the baseline executable to both arms."
revisit_when = "Rebuild each pinned revision in a dedicated target and rerun the same 32-registration page pairs after executable digests differ and the candidate terminal-page regression passes."
anchor = "stopped-attempt"
+++

# Terminal delivery page filtering on a long active Team

## Preregistration

Compare baseline `e6013402c59cd669f01d6db4aec118197e040f7e` with
candidate `bbe1dc34f8f34155a74a1d66c7f389d64e02c975`. The change adds
terminal checks to `packages/storage/src/ledger/recovery.rs:298` and
`packages/storage/src/ledger/cancellation.rs:117`. Use their public Storage
methods with matching cursors on the same fixture per backend. Compare
ordered candidates and cursors after every call. Treat an error, skipped
Team, or mismatched result as a stop for that cohort and retain the attempt.

Use one active synthetic Team per Ledger, approximately 30,000 Events,
with a 32-registration page followed by nonterminal history. Compare closed
Tasks, open deferred Tasks, successor registrations, 31 closed Tasks plus
one successor, received cancellation notices, and undelivered cancellation
notices. Put the successor predecessors before the supplied cursor.
Use zero unrelated concurrent operations, one call in flight, and warm
connections and database cache. Use optimized Rust test builds with the
existing test-only history counters. The client runs on a shared Apple
Silicon macOS host. Record PostgreSQL 19 SCRAM and SQLite versions,
environment and executable digests with the results.

Measure method wall time, history statements and returned history rows.
On PostgreSQL, obtain actual scan loops, rows returned and filtered,
shared buffer hits/reads, and executor elapsed time with
`EXPLAIN (ANALYZE, BUFFERS)` outside the timed method calls. Distinguish
executor elapsed from backend CPU and logical row counts from bytes on the
wire. Use structurally empty pages as controls when a cohort contains no
registrations for the other method.

Run two warm-ups per process, then 32 A/A pairs and 32 A/B pairs per cell.
Alternate which process runs first. Report medians, nearest-rank p95,
and the p95 absolute A/A paired difference. Tail values are descriptive.
Call latency movement clear when the absolute median difference exceeds
both 5% of baseline and the p95 absolute A/A difference. Classify database
work directly by changes in visits, buffers and returned rows. This is a
diagnosis of an existing fix, with no product or adoption change in scope.

Use binary serialization in the PostgreSQL plans to estimate result data
volume. Also take Linux backend user and system ticks around 32 warm
executions of each plan statement with per-node timing disabled. This
includes the database work of EXPLAIN instrumentation and serialization, and
excludes sending the actual event rows. Report the 100 Hz tick resolution.

For the full-sweep extension, use two active Teams of 16,691 and 13,493
Events, 2,466 ordinary registrations including the 35 predecessors, and
35 NULL-assignment successor registrations. All their Tasks close. Test
successors on 35 distinct pages and in one consecutive block crossing two
pages. Hold Team sizes and registration counts fixed and follow both
revisions from cursor zero through the final empty page. Compare actual
history reads and the number of Ledger result rows. This is a deterministic
count comparison with one sweep per revision, backend, and placement.

## Conditions

The client used an Apple M1 Max with eight performance and two efficiency
cores, macOS 27.3 (26C62), Rust 1.101.0, and Cargo's release test profile.
PostgreSQL 19.0 ran in an ARM64 Linux VM with 2 vCPUs and 4 GiB RAM. It
used SCRAM-SHA-256 on local and host HBA rules, 128 MiB shared buffers,
JIT off, and autovacuum off, with an explicit `ANALYZE` after seeding. The
fixture had no unrelated client, Server, or Worker. Both product revisions
used the same database, no concurrent writes, and one warm method call at a
time. The macOS host was shared and CPU scheduling followed host defaults.
The sampled one-minute loads are in the
[environment record](fixtures/terminal-delivery-pages/environment.txt).

[The Rust harness](fixtures/terminal-delivery-pages/trial.rs) uses Storage
migrations and appends valid synthetic transitions. The tail consists of
valid Task issues with no registrations so that a missing terminal match
must search the long suffix. Close, cancel, and receipt Events follow their
registrations promptly. The successor cases close the underlying Tasks and
put the predecessor registrations before the scan cursor. The open deferred
and undelivered cancellation cases keep eligibility through the end of the
history. For the cancellation cohorts, their ordinary registrations also
form a full deferred page. The other cancellation scans are empty controls.
Full sweeps cover the two active Teams and the deferred scan. Other Team
sizes, notice traffic, and live writes fall outside these measurements.

Copy `trial.rs` beside each pinned revision's
`packages/storage/src/ledger/delivery_scan_tests.rs` as
`terminal_page_trial.rs` and add the following line to the end of that test
module.

```rust
include!("terminal_page_trial.rs");
```

Build both test binaries under the shared heavy-check wrapper using a
separate dedicated `CARGO_TARGET_DIR` for each revision.

```sh
cargo test --locked --release -p azami-storage --lib --no-run --message-format=json
```

Copy the executable before building the other revision. Point
`TRIAL_CANDIDATE` at the absolute candidate executable. Run the baseline
executable with the appropriate exact test name.

```sh
./baseline-bin ledger::delivery_scan_tests::terminal_page_trial::measure --exact --ignored --nocapture
./baseline-bin ledger::delivery_scan_tests::terminal_page_trial::measure_sweeps --exact --ignored --nocapture
```

Use `TRIAL_BACKEND=sqlite` and then `TRIAL_BACKEND=postgres`. For PostgreSQL give
the existing test fixture its isolated `AZAMI_TEST_POSTGRES_ADMIN_URL` and
`AZAMI_TEST_POSTGRES_DISPOSABLE=1`. Linux backend CPU sampling requires
read access to `/proc/self/stat` in that disposable database. Binary and
fixture checksums accompany the raw journal. The
[page driver delta](fixtures/terminal-delivery-pages/page-driver.patch)
reconstructs the source for the original combined run from the final
harness. Only the full-sweep setup and driver selection differ.

### Stopped attempt

The first two harness compilation attempts failed before a timed call.
SQLx required explicit approval of the composed EXPLAIN string, which
contains only SQL extracted from pinned source plus fixed EXPLAIN options.
The sweep also lacked a standard-library collection import. The third
attempt was stopped during SQLite sampling when both binary digests matched.
Cargo had marked the candidate test artifact fresh in a shared target
directory and reused the baseline binary. The 848 recorded invocations
from that attempt are retained separately and excluded from the comparison.
The retry used a separate dedicated
target directory per revision and required distinct executable digests and
a passing candidate terminal-page regression before measuring.

The first full-sweep setup attempted to reuse filler Event IDs across the
two Teams. The unique Event ID constraint rejected the seed before any
sweep sample. The retry assigned disjoint filler IDs and ran the sweeps
separately. The completed single-Team pairs from fresh databases precede
that setup failure and use identical code and fixture inputs for those
cohorts.

## Results

### SQLite 3.54.1

Per invocation, milliseconds. Each cell has 32 A/A pairs and 32 A/B pairs.
A/A spread is the p95 absolute within-pair difference. All restores in
these single-Team cohorts read exactly 30,000 Events.

| Page | Method | Median / p95 before → after (ms) | A/A spread (ms) | Restores before → after |
| --- | --- | ---: | ---: | ---: |
| Closed | deferred | 134.270 / 157.907 → 0.292 / 0.480 | 7.231 | 1 → 0 |
| Closed | cancellation | 3.528 / 3.867 → 3.575 / 4.361 | 0.708 | 0 → 0 |
| Open | deferred | 136.799 / 149.016 → 288.006 / 302.743 | 23.447 | 1 → 1 |
| Open | cancellation | 3.700 / 4.373 → 3.754 / 4.266 | 0.614 | 0 → 0 |
| Successors | deferred | 135.463 / 157.620 → 280.169 / 300.433 | 26.189 | 1 → 1 |
| Successors | cancellation | 3.802 / 4.185 → 3.847 / 4.202 | 0.396 | 0 → 0 |
| 31 closed + 1 successor | deferred | 133.085 / 136.683 → 139.192 / 141.528 | 8.384 | 1 → 1 |
| 31 closed + 1 successor | cancellation | 3.689 / 4.358 → 3.698 / 4.066 | 0.637 | 0 → 0 |
| Notice received | deferred | 135.756 / 154.784 → 0.292 / 0.378 | 16.273 | 1 → 0 |
| Notice received | cancellation | 134.877 / 151.199 → 0.303 / 0.448 | 23.077 | 1 → 0 |
| Notice undelivered | deferred | 133.222 / 146.522 → 0.281 / 0.347 | 21.591 | 1 → 0 |
| Notice undelivered | cancellation | 134.494 / 145.765 → 279.804 / 295.427 | 6.269 | 1 → 1 |

Both methods returned the same ordered candidates and cursors in every
pair. The open deferred and undelivered cancellation pages returned 32
candidates each. Every other page returned no candidates. Empty
cancellation controls returned no Ledger Event rows. The populated scans
returned 32 registration rows plus 30,000 rows per restore. The open
deferred method was 2.11× slower at the median, the all-successor
deferred method 2.07×, and the undelivered cancellation method 2.08×.
The mixed page retained one restore and its median shift was within A/A
spread.

### PostgreSQL 19.0

Per invocation, milliseconds. Each cell has 32 A/A pairs and 32 A/B pairs.
Candidate lists, cursors, and restoration and Event row counts had the
same outcomes as SQLite.

| Page | Method | Median / p95 before → after (ms) | A/A spread (ms) | Restores before → after |
| --- | --- | ---: | ---: | ---: |
| Closed | deferred | 78.125 / 79.824 → 1.827 / 8.341 | 7.677 | 1 → 0 |
| Closed | cancellation | 6.546 / 7.574 → 6.413 / 7.532 | 1.735 | 0 → 0 |
| Open | deferred | 91.558 / 99.033 → 245.030 / 257.673 | 4.321 | 1 → 1 |
| Open | cancellation | 6.681 / 7.923 → 6.419 / 7.904 | 1.786 | 0 → 0 |
| Successors | deferred | 77.477 / 81.899 → 230.679 / 241.246 | 8.037 | 1 → 1 |
| Successors | cancellation | 6.660 / 8.100 → 6.619 / 7.952 | 1.830 | 0 → 0 |
| 31 closed + 1 successor | deferred | 78.104 / 84.152 → 84.142 / 87.796 | 5.293 | 1 → 1 |
| 31 closed + 1 successor | cancellation | 6.846 / 9.040 → 6.838 / 7.869 | 2.031 | 0 → 0 |
| Notice received | deferred | 76.862 / 79.175 → 1.697 / 7.973 | 3.936 | 1 → 0 |
| Notice received | cancellation | 78.134 / 95.664 → 1.843 / 15.718 | 4.383 | 1 → 0 |
| Notice undelivered | deferred | 78.206 / 80.409 → 1.788 / 7.947 | 4.523 | 1 → 0 |
| Notice undelivered | cancellation | 77.966 / 82.967 → 233.984 / 256.438 | 3.760 | 1 → 1 |

The plans below sum the page query and, when the method restored the Team,
one execution of the unchanged history query. Visits are the Event scan
nodes' actual rows plus rows removed by filter or recheck, multiplied by
loops and rounded. They approximate visible tuples considered and exclude
internal index entries. Shared hits are root-level block counts summed
over the applicable queries, with repeated hits counted each time. Every
listed plan had zero shared read blocks. Serialized KiB are sums of
PostgreSQL's rounded binary output volumes. The open case's separate,
unchanged peer-order probe returned one gate row per execution and visited
zero Ledger Events. The table covers Ledger Event queries.

The CPU figures are warm query-batch estimates per invocation, including
binary serialization and EXPLAIN overhead, from user plus system backend
ticks. The 100 Hz clock gives approximately 0.31 ms resolution when
averaged over 32 executions. These diagnostic statements ran separately
from the Storage timings with bound values on warm data. The timings
include normal client work and prepared-statement reuse.

| Page | Method | Event visits before → after | Shared hits before → after | Event rows returned before → after | Serialized KiB before → after | Backend CPU ms before → after |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Closed | deferred | 60,000 → 30,096 | 2,810 → 1,435 | 30,032 → 32 | 11,165 → 2 | 18.13 → 4.69 |
| Closed | cancellation | 30,000 → 30,000 | 1,362 → 1,362 | 0 → 0 | 0 → 0 | 3.75 → 4.69 |
| Open | deferred | 60,000 → 1,018,400 | 2,812 → 49,039 | 30,032 → 30,032 | 11,174 → 11,174 | 17.50 → 175.63 |
| Open | cancellation | 30,000 → 30,000 | 1,363 → 1,363 | 0 → 0 | 0 → 0 | 4.38 → 4.38 |
| Successors | deferred | 30,094 → 984,398 | 1,452 → 47,520 | 30,032 → 30,032 | 11,156 → 11,156 | 13.44 → 162.81 |
| Successors | cancellation | 30,000 → 30,000 | 1,364 → 1,364 | 0 → 0 | 0 → 0 | 3.44 → 4.06 |
| 31 closed + 1 successor | deferred | 60,000 → 89,919 | 2,810 → 4,317 | 30,032 → 30,032 | 11,165 → 11,165 | 18.44 → 23.13 |
| 31 closed + 1 successor | cancellation | 30,000 → 30,000 | 1,362 → 1,362 | 0 → 0 | 0 → 0 | 3.75 → 4.06 |
| Notice received | deferred | 60,000 → 30,064 | 2,811 → 1,436 | 30,032 → 32 | 11,166 → 2 | 17.50 → 4.69 |
| Notice received | cancellation | 60,000 → 30,032 | 2,808 → 1,433 | 30,032 → 32 | 11,166 → 2 | 17.19 → 3.44 |
| Notice undelivered | deferred | 60,000 → 30,064 | 2,812 → 1,436 | 30,032 → 32 | 11,169 → 2 | 18.44 → 4.69 |
| Notice undelivered | cancellation | 60,000 → 1,017,312 | 2,809 → 48,997 | 30,032 → 30,032 | 11,169 → 11,169 | 17.81 → 172.81 |

The open deferred and undelivered cancellation pages each ran the
terminal subplan 32 times with zero matches. Their combined Ledger visits
rose about 17×, while both continued to return 30,032 Event rows. The
all-successor deferred page also ran 32 unsuccessful probes. Its baseline
registration scan used the cursor index and visited only 94 Event rows,
making the total increase 32.7×. The mixed page ran 31 short successful
probes and one long unsuccessful probe. Its total visits rose 1.50×
and its median 1.08×, with the same history returned.

Closed and received-notice pages dropped the full history read when every
registration was terminal. For example, the closed deferred page returned
32 Event rows instead of 30,032 and used 1,435 shared block hits instead
of 2,810. The successful correlated checks add a small amount of work
to their registration query and remove the larger history query from
the method.

### Full deferred sweep

Both backends completed 80 calls per arm for each layout, consisting of
79 nonempty pages and the final empty page. Both returned identical
cursors and empty candidate lists throughout. The final column includes
the page query's 2,501 returned registration rows. Each layout has one
sweep per revision and backend.

| Backend | Successor layout | Restores before → after | History Event rows before → after | Total Event rows before → after |
| --- | --- | ---: | ---: | ---: |
| SQLite | Spread across 35 pages | 157 → 35 | 2,371,043 → 523,423 | 2,373,544 → 525,924 |
| SQLite | Clustered across two pages | 157 → 3 | 2,371,043 → 46,875 | 2,373,544 → 49,376 |
| PostgreSQL | Spread across 35 pages | 157 → 35 | 2,371,043 → 523,423 | 2,373,544 → 525,924 |
| PostgreSQL | Clustered across two pages | 157 → 3 | 2,371,043 → 46,875 | 2,373,544 → 49,376 |

The spread case retained one restore per successor page. The clustered
case retained three distinct Team-page restores across two pages.
Returned Event rows fell 77.8% and 97.9%, respectively. The sweep compares
restoration and return counts. The page trials supply the latency,
backend CPU and visits data.

### Originals and verification

The [evidence directory](fixtures/terminal-delivery-pages/) contains
the page and sweep journals for both backends, the stopped duplicate-binary
attempt, the fixture and source delta, the build and environment metadata,
and [SHA-256 checksums](fixtures/terminal-delivery-pages/SHA256SUMS).
The page journals each contain 1,536 timed invocations and retain the
subsequent sweep seed failure. All 768 pairs on each backend matched
the cursor, candidate count and ordered candidate digest. All four
corrected sweeps and the candidate's terminal-page regression on each
backend completed successfully.

## Decision

Declined on 2026-12-28. Unresolved pages regressed on both backends.
PostgreSQL's median reached 3.00 times baseline for undelivered
cancellations and 2.98 times for successor-only deferred pages. When a
terminal match is absent, the correlated subplan can scan the Team's
long suffix once per registration and retain the full history read.
A closed predecessor supplies no match for a NULL-assignment successor
on an active Team. One surviving registration keeps that Team's restore
for the page, so successor placement determines the sweep's savings.

Failure isolation also informed the decision. Evaluating stored payloads
in the candidate-page query puts that work ahead of the existing
Team-local restore and skip. A payload evaluation error at that boundary
can fail the whole page, affecting healthy Teams alongside the Team
with the malformed Event. The timing fixture contained valid Events.
The corruption concern is a correctness reason for the decision and
was outside the measured cohorts. SQLite engine-level CPU and page
visits were also outside the measurement.

The restoration and return counts are deterministic for these inputs.
Query plans, buffer visits, CPU and elapsed times depend on database
statistics, engine and hardware. The observed sizes are for the
synthetic active histories, warm reads and shared host in this trial.

## Revisit conditions

The [shared-history follow-up](delivery-shared-history-cost.md) tracks the
comparison with the replacement and its replay slot correction.

The baseline for the next trial is `e6013402c`. Its full sweep restored
157 Team-page histories in each layout and returned 2,373,544 Event rows
on each backend. The completed `bbe1dc34f` journals remain available
as historical measurements.

The next candidate will use the existing shared history through
`WriterHistories::snapshot` and read newly appended Events after the
validated prefix. Reuse the fixture generator, method timer,
ordered-output check, and both full-sweep cursor loops from
[`trial.rs`](fixtures/terminal-delivery-pages/trial.rs). Keep the same
30,000-Event page cohorts and both 2,501-registration layouts. The SQL
plan extractor describes the two original pinned revisions. Use the
replacement's actual history and page statements for its plan evidence.
Record the first access, an unchanged repeat, and a repeat after a
controlled append so the counters distinguish full restores from suffix
reads.

Require equal ordered candidates and cursors. For all-open,
all-successor and undelivered pages, keep any median regression against
the pre-filter baseline within the larger of 5% and the p95 A/A paired
difference. Bound PostgreSQL Event visits to the registration query
plus at most one full Team history scan on those pages. In a separate
correctness case, place an unreadable Team and a healthy Team on the same
page and verify that the healthy Team's candidates and cursor advancement
survive the unreadable history.

## Cleanup

The isolated PostgreSQL cluster contained zero experiment databases
before shutdown. The container was removed, its loopback listener was
unavailable, and the dedicated VM reported stopped. The SQLite fixture
processes exited and the fixture files closed. The files left by the
interrupted duplicate-binary attempt were removed after identifying their
owning process. [Cleanup record](fixtures/terminal-delivery-pages/cleanup.txt)
