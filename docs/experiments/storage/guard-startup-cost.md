+++
date = "2026-12-15"
topic = "storage"
trial_kind = "latency"
title = "Measure the Ledger startup guard"
status = "Adopted"
reason = "Median added storage startup time was 0.056 ms for SQLite and 1.969 ms for local PostgreSQL, within the registered limits."
+++

# Ledger startup guard

This trial measured the marker-based candidate. The version-and-checksum
guard replaced that candidate, so these measurements describe the earlier
implementation.

## Preregistration

Compare the storage startup boundary on an idle, initialized Ledger with all
migrations applied. Use the previous sequence, `Storage::connect_with_timeout`
followed by `Storage::migrate`, as A and `Storage::open_ledger` as B. Use the same
binary and the same local SQLite file or PostgreSQL schema. Run sequentially,
dropping each returned pool and keeping database startup and setup outside the
timer. Collect eight A/A and eight A/B pairs per backend, alternating order.
Report monotonic elapsed milliseconds and paired differences. A median added
cost of at most 10 ms for SQLite and 15 ms for local PostgreSQL is the initial
criterion. The test isolates storage startup and does not measure listener
readiness or remote database latency.

The [fixture source](fixtures/guard-startup/measure.rs) is included
temporarily from `packages/storage/src/sqlite/admission_tests.rs` as
`startup_timing`. Build the `azami-storage` unit test binary, then run
`sqlite::admission_tests::startup_timing::measure_guard_startup` with
`--exact --ignored --nocapture` and the disposable PostgreSQL test
environment. The fixture creates its own schema and a temporary SQLite
file. Keep the JSONL rows emitted by the run.

## Result

Measured on a shared Apple Silicon macOS development host with 18 logical
CPUs. The one-minute load was 14.86 before and after the 1.37 s run.
Colocated checks were active. PostgreSQL 19.0 ran on the same host over a
private Unix socket. SQLite used a local temporary file.

A runs the storage calls from baseline `5cd27629` inside the same debug
binary as B. B runs the guard in this candidate. The measured product diff
from that baseline had SHA-256
`1edfd00f8bd27cda914ca3200552995ff717d378061150c0c9346833910afbbc`.
The final code removes an unused import after measurement.

Entry points are `apps/server/src/lib.rs:451` and
`packages/storage/src/lib.rs:133`. All rows use milliseconds. The delta is
the second member minus A within each pair, regardless of execution order.

| Backend | Comparison | Pairs | A median | Other median | Median paired delta | Paired delta range |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| SQLite | A/A | 8 | 0.749 | 0.817 | +0.057 | −0.796 to +11.922 |
| SQLite | A/B | 8 | 0.814 | 0.893 | +0.056 | −0.339 to +0.496 |
| PostgreSQL | A/A | 8 | 7.351 | 7.694 | −0.212 | −1.368 to +4.110 |
| PostgreSQL | A/B | 8 | 6.720 | 8.405 | +1.969 | −0.738 to +3.210 |

Both observed median deltas meet the registered limits. Both A/B ranges
overlap the corresponding A/A range. Keep the guard and treat these values
as local bounds on the observed cost, with no extrapolation to a remote
database, a cold start, or a particular production tail latency.

[Raw samples](fixtures/guard-startup/samples.jsonl) SHA-256
`2a1a91589c9c2fa713f51a01f24c453d724768b83edcedabe39d7d4c8572ca5f`.
