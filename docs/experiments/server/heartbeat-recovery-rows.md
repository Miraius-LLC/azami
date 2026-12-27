+++
date = "2026-12-27"
topic = "server"
trial_kind = "latency"
title = "Return only placements needing heartbeat recovery"
status = "Declined"
reason = "At 200 seats PostgreSQL gained at most 0.070 ms while SQLite slowed. At 10 seats both backends slowed, and the baseline median stayed below 2.4 ms."
revisit_when = "Repeat the matched recovery-decision measurement at an order of magnitude more seats or if measured heartbeat recovery exceeds 100 ms."
+++

# Heartbeat recovery rows

## Preregistration

Baseline: `904e42d09` with the unchanged recovery query. Compare that query
with database-side filtering after the same observation in SQLite and
disposable PostgreSQL 19. Seed 10 and then 200 occupied windows on one Node
and measure one read per size with zero and one pending attachment. Record
returned rows and elapsed wall time for one storage read, including checkout,
the read transaction, and row decoding. Exclude database startup, fixture
writes, and Worker RPC time. Bound each comparison run to one minute.
The acceptance gate is exactly zero and one returned rows regardless of the
number of healthy seats, with existing recovery behavior preserved; single
timings are descriptive. The [earlier prototype](historical-recovery-and-concurrency.md#heartbeat-window-rows)
used a different workload and latency gate.

## Conditions

The SQLite pair ran on an Apple silicon Mac, with other activity present and
load uncontrolled. Both runs used Rust 1.101.0 and the same debug storage
fixture with a private WAL file. The candidate storage and Server source blobs are
`3b086872f981c11dbc3861b8e0c69855726e7889` and
`ef74c664608181c2c4623783023bb7efa7034692`. The baseline executable includes the assertion and
timing markers over the original query. The candidate keeps the measured
inputs and adds untimed window-identity controls. The PostgreSQL pair ran
on an Apple silicon laptop against PostgreSQL 19.0 in a disposable Linux
VM with 2 virtual CPUs and 4 GiB RAM. One-minute host load was 10.34 when
the PostgreSQL workload started. Benchmark runs used the same debug test
binary for both arms on each backend to avoid build or fixture drift.

## Results

Time is milliseconds per Ledger read, one observation per cell. There was no
A/A run; timing variance is unmeasured.

| Backend | Occupied seats | Placements needing recovery | Rows before → after | ms before → after |
| --- | ---: | ---: | ---: | ---: |
| SQLite | 10 | 0 | 10 → 0 | 0.277 → 0.412 |
| SQLite | 10 | 1 | 10 → 1 | 0.144 → 0.204 |
| SQLite | 200 | 0 | 200 → 0 | 0.496 → 0.779 |
| SQLite | 200 | 1 | 200 → 1 | 0.533 → 0.650 |
| PostgreSQL 19 | 10 | 0 | 10 → 0 | 2.702 → 3.251 |
| PostgreSQL 19 | 10 | 1 | 10 → 1 | 1.602 → 1.679 |
| PostgreSQL 19 | 200 | 0 | 200 → 0 | 2.628 → 3.120 |
| PostgreSQL 19 | 200 | 1 | 200 → 1 | 1.963 → 2.326 |

The first candidate used an unconstrained inner join. At 200 seats it
returned zero and one rows, taking 28.634 and 28.137 ms respectively. The
final query drives SQLite's existing Node and pane index from the observed
rows by fixing the join order. Both 200-seat reads then took under 0.8 ms.

### Follow-up decision gate

Measure through the recovery decision as well as the storage read. On the
same fixture and pool, alternate which arm goes first in each pair. Discard
10 warm-up pairs and retain 200 samples per arm and case. Time the old
query plus the in-memory eligibility predicate, and the candidate from
building the observation input through the last candidate lookup. Both
arms count only eligible placements and assert the same count before
retaining a sample. Exclude network RPC and executing the repairs. Report
the midpoint median and nearest-rank p95. Keep the two workloads under a
combined minute and use the PostgreSQL and 200-seat medians for the
adoption decision.

| Backend | Seats | Recovery candidates | Old median / p95 (ms) | Candidate median / p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| SQLite | 10 | 0 | 0.092 / 0.186 | 0.135 / 0.239 |
| SQLite | 10 | 1 | 0.091 / 0.162 | 0.132 / 0.213 |
| SQLite | 200 | 0 | 0.492 / 0.594 | 0.543 / 0.608 |
| SQLite | 200 | 1 | 0.548 / 0.824 | 0.573 / 0.679 |
| PostgreSQL 19 | 10 | 0 | 1.693 / 2.083 | 1.706 / 2.186 |
| PostgreSQL 19 | 10 | 1 | 1.729 / 2.091 | 1.746 / 2.121 |
| PostgreSQL 19 | 200 | 0 | 2.347 / 2.752 | 2.277 / 2.662 |
| PostgreSQL 19 | 200 | 1 | 2.352 / 2.764 | 2.306 / 2.712 |

The paired workload took 0.64 s on SQLite and 4.53 s on PostgreSQL, a
combined 5.17 s including test fixture setup. Both old row-count assertions
failed with `[10, 10, 200, 200]`; both candidate assertions passed with
`[0, 1, 0, 1]`. The existing Server windows suite passed 34 SQLite
tests and 4 focused PostgreSQL tests, including late attachment and
reattachment after reboot. Strict Storage and Server library Clippy passed.

[Raw samples](heartbeat-recovery-samples.tsv) contain the unrounded
single reads and all 200 samples per decision cell, sorted within each arm.
SHA-256 of the extracted TSV:
`2c16e8d671dc3c8db90bc75bea4cb74c0d8667c649f965e0c042d7162e8299eb`.
SHA-256 of the original SQLite and PostgreSQL decision logs respectively:
`4f7f85ac94deda43e132832622e08fcf25774ce3d1fbe31d81b37342d50bdefa`
and `f0f360f2192e6b7bf71e81ed357fee56683f79794effac84f7b5254628e2e2ef`.

## Decision

The candidate is declined. At 200 seats, PostgreSQL median fell by
0.070 ms (3.0%) and 0.046 ms (1.9%), while SQLite rose by 10.3% and 4.6%.
The 10-seat median rose on both backends. The baseline medians were below
2.4 ms, so reducing the returned row count does not justify the additional
73 lines and query complexity at the measured sizes. Keep the existing
implementation and close the TODO. The row-count result is independent of
the machine; the timing result describes these debug fixtures. Production
release builds and full heartbeat latency were not measured.

## Revisit conditions

Revisit if a Node commonly has an order of magnitude more seats
(approximately 2,000), or if measured heartbeat recovery exceeds 100 ms.
Repeat the paired sample on both backends through the recovery decision.
If triggered by a live measurement, also check whether the Ledger read
accounts for the delay before changing the query.
