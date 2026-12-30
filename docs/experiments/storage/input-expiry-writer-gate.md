+++
date = "2026-12-30"
topic = "storage"
trial_kind = "io"
title = "Avoid writer admission before input expiry"
status = "Adopted"
reason = "Future admissions stayed pending while Ledger writer acquisitions fell from 40 to zero on each database."
+++

# Avoid writer admission before input expiry

## Preregistration

Baseline `eba5a3839`. Run isolated synthetic fixtures on a shared
physical Apple Silicon macOS machine using debug Rust test binaries,
one test at a time. Capture the toolchain, load, resource conditions,
fixture and binary digests at execution. Exclude warmups and preserve
failures separately.

Use `packages/storage/src/ledger/input_expiry.rs:157` with a real
committed Task admission on isolated SQLite and PostgreSQL 19 Ledgers.
Compare writer acquisition counts and descriptive median/p95 wall time
for 40 warm checks (two baseline cohorts of 20, then two candidate
cohorts of 20) after warming the readers. One unresolved future-deadline
admission must stay Pending and leave its outcome unchanged. Check
expiry after the deadline through the existing replay and receipt tests.
Adopt if all early checks avoid the writer on both databases and the
under-writer rechecks for eligible work are preserved. Wall time is
descriptive because these are sequential debug runs on a shared machine.

## Conditions

Physical Apple M5 Pro, macOS 27.3, rustc 1.101.0, debug server unit tests.
One fixture at a time on a shared host. SQLite used a disposable WAL
file. PostgreSQL 19.0 used a disposable local VM with two CPUs and 2 GiB
of RAM. The host's one-minute load was 15.36 to 13.07 in the baseline
run and 35.81 to 32.77 in the candidate run. CPU frequency and per-core
use were not recorded.

The measurement used the baseline with the test instrumentation, then
the same fixture with the early reader gate. The measured revisions were
`7e86ac583` and `4f1615a77`. The after binary SHA-256 was
`68972124e77d3ed45a58b2a9e2958f9713985dbb4c15813e66aaf06947cfc949`.
The baseline binary was rebuilt in place before its digest was taken.
Apply the [sampling patch](fixtures/input-expiry-writer-gate/probe.patch)
to the retained regression test, then use:

```sh
J28_EXPIRY_MEASURE=1 cargo test --locked -p azami-server --lib \
  sqlite_input_expiry_before_deadline_uses_no_writer -- --nocapture
J28_EXPIRY_MEASURE=1 cargo test --locked -p azami-server --lib \
  postgres_input_expiry_before_deadline_uses_no_writer -- --ignored --nocapture
```

Set up the disposable PostgreSQL service using the development guide.
The synthetic admission is persisted with a 60-second deadline. The test
runs against the same candidate until the sample set is complete.
Warmup samples 0 and 1 are excluded. Ordinary execution uses one check
and asserts no writer acquisition.

## Results

Each row contains 20 early checks. Latency is p50 / p95 / p99 in µs.
The two baseline cohorts (A/A) and two candidate cohorts were run in
sequence. The timing is descriptive because the order and host load
differed. Writer counts come from the actual acquisition entry point.

| Engine | Cohort | Writer acquisitions | Latency |
| --- | --- | ---: | ---: |
| SQLite | A1 | 20 | 227.17 / 326.63 / 332.46 |
| SQLite | A2 | 20 | 229.63 / 310.58 / 352.67 |
| SQLite | B1 | 0 | 345.50 / 447.00 / 502.63 |
| SQLite | B2 | 0 | 342.50 / 490.25 / 492.92 |
| PostgreSQL 19 | A1 | 20 | 7,090.50 / 16,376.21 / 17,495.79 |
| PostgreSQL 19 | A2 | 20 | 4,080.08 / 5,966.42 / 6,447.88 |
| PostgreSQL 19 | B1 | 0 | 2,953.83 / 3,934.21 / 4,079.17 |
| PostgreSQL 19 | B2 | 0 | 2,840.13 / 3,341.46 / 3,368.67 |

Both baseline tests returned Pending and failed the acquisition
assertion with 42, including warmups. Both candidate tests returned
Pending and passed with zero. No early check called the lease
confirmation callback. SQLite's observed warm median increased by
about 0.11 ms. The PostgreSQL wall-time difference cannot be separated
from the host and VM conditions.

[Raw samples](fixtures/input-expiry-writer-gate/samples.tsv) SHA-256
`825280e0def1a5e561603c5df4b695eb1f8136f7d5627f17fa448aabfcfeb569`.

## Decision

Read the database clock before approaching the writer for an unresolved
admission. Reserve the writer for work that can be due. The same writer
checks the history, database time and lease before settling. The early
work reduction is engine-independent for these paths. The measured wall
time depends on the machine and workload. Every unresolved check adds
a clock query inside the existing read transaction, including checks
that proceed to the writer. The adoption criterion is writer
availability during the lease, with no latency improvement claimed.

## Revisit conditions

Repeat on the same admission workload if reader overhead increases, or
if due candidates become common enough to warrant measuring the extra
clock query under concurrent writer pressure.
