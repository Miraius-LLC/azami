+++
date = "2026-12-21"
topic = "server"
trial_kind = "wall"
title = "Measure the direct Report upgrade on a retained PostgreSQL Ledger"
status = "On hold"
reason = "Migration held writers for at most 2.892 ms in the three observed lock samples. The retained deployment decision is pending approval."
revisit_when = "Repeat with representative delivery counts and a competing writer if the Ledger or DDL changes."
+++

# Direct Report migration on a retained Ledger

## Preregistration

Use PostgreSQL 19 and the historical migrations through 0018. Seed 80,000
synthetic Events and 32,000 direct delivery rows. Preserve all Events and all
delivery state. Run migration 0019 in the normal explicit migration
transaction. Measure elapsed wall time and the wait for a concurrent writer.
Compare with two baseline writer samples and with an independent constraint
validation run. Keep the same fixture and database settings across trials.

Use three serial trials and a concurrent writer on the same disposable database.
For the validation comparison, the writer changes a waiting delivery row.
Use `NOT VALID` only if the old constraints imply that every existing row
satisfies the new constraints and new writes are still enforced. If the writer
does not overlap, report the writer wait as unobserved. Require a short
maintenance interval before considering the migration for a retained Ledger.

## Conditions

The baseline schema is the retained Ledger at `a31f0daa` through PostgreSQL
0018. The candidate is migration
`0019_direct_report_delivery.sql`.
The candidate SQL SHA-256 is
`8d27d2e5ca3ecc332b907236904d1e0cd0372cba5baa83519f4a188e9a9a3caa`.
The production adapter entry point is `packages/storage/src/postgres.rs:343`.
The PostgreSQL 19.0 container ran in an ARM64 Linux VM with two virtual CPUs
and 5 GiB RAM on a shared Apple Silicon macOS 27.3 host. CPU affinity,
co-located activity and load at sample boundaries are Unverified.
The writer probe repeatedly took the same advisory lock as the adapter,
updated one waiting row and committed. An overlapping sample is one
whose writer transaction overlapped the SQL interval. Lock acquisition
includes scheduling and advisory lock time. The adapter test separately
includes migration bookkeeping, its session lock and commit.
The first two launches did not reach the database because the client
address was missing. They produced no samples.

## Results

| Trial | SQL elapsed (ms) | Writer samples | Longest writer transaction (ms) | Longest advisory lock wait (ms) |
| --- | ---: | ---: | ---: | ---: |
| Baseline 1 | Not measured | 100 | 6.315 | 0.093 |
| Migration 1 | 5.224 | 1 overlapping | 3.442 | 2.892 |
| Validate 1 | 6.237 | 3 overlapping | 0.521 | 0.016 |
| Baseline 2 | Not measured | 100 | 4.871 | 0.075 |
| Migration 2 | 3.467 | 1 overlapping | 1.806 | 1.302 |
| Validate 2 | 6.368 | 2 overlapping | 1.385 | 0.014 |
| Migration 3 | 4.342 | 1 overlapping | 2.762 | 2.243 |
| Validate 3 | 9.702 | 2 overlapping | 6.065 | 0.015 |

The A/A spread between baseline maximum lock waits was 0.018 ms. Three
migration and three independent validation arms each had a concurrent
writer. These observations do not establish a tail bound under load.
The explicit migration through the Storage adapter took **11.146 ms** in
one separate run. The injected SQL error after the schema changes left the
previous schema and delivery rows in place. Successful migration preserved
all 80,000 Event rows and 32,000 delivery rows. No historical Report was
backfilled. Timings depend on the machine and load.

- Run `cargo xtask experiment direct-report-migration` with `psql` pointed at a disposable PostgreSQL 19 instance and `AZAMI_TEST_POSTGRES_DISPOSABLE=1`. The runner loads the historical SQL from Git. The original probe at `144ef2ec5` has SHA-256 `b294aa58505815ffeef8d41176c96147cd381fbf6392d764bed4e38eb24013e5`.
- [Fixture](fixtures/direct-report-migration/seed.sql), SHA-256 `d3d114b8f1c416c2210039d57ab76e195d9f734b02671638ad7f290558824c36`.
- [Sample output](fixtures/direct-report-migration/samples.tsv), SHA-256 `879a3324d43b16b72827840e4d52b24cfb507499d58f08a1d0ce25cc93dbb8f7`.

## Decision

Retain the explicit migration. PostgreSQL adds the constraints as
`NOT VALID` to avoid scanning under the migration's writer lock. Existing
rows satisfy them by construction: the old schema already requires a
Message reference and the new Event reference is null. New writes are
checked immediately. Separate validation allowed the probe writer to
continue. The retained deployment requires approval.

## Revisit conditions

Repeat on a representative disposable Ledger if delivery row counts or the
migration change. Include waiting writers and inspect any long lock intervals.
