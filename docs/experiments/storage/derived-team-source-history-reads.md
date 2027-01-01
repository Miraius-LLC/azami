+++
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Reuse committed source Team history when creating a derived Team"
status = "Adopted"
reason = "Warm creation decoded no source Events instead of 20,000, and the median fell from at least 120 ms to at most 7 ms on both backends."
+++

# Derived Team source history reads

## Preregistration

Compare `Storage::append_seating_with_notice` for
`RunTransition::StartWithSeating` with `source_run: Some(source)`
(`packages/storage/src/ledger/seating.rs:146`) when a seated coordinator
creates a derived Team from an active source Team with 20,000 committed
Events on isolated SQLite and PostgreSQL 19 Ledgers.

Run two baseline cohorts (`A1`, `A2`) and two candidate cohorts (`B1`,
`B2`) per database on the same Apple Silicon macOS development host,
one cohort at a time. Each cohort seeds a fresh 20,000-Event source
Team, warms `writer_histories`, runs two untimed warm-up derived Team
creations, and records 15 timed derived Team creations under the Ledger
writer lock.

Primary metrics are history SQL statements and decoded Event rows per
derived Team creation, paired with p50, p95, and p99 wall time in
microseconds (tail estimates from 15 samples per cohort are
descriptive). Preserve coordinator authority checks (`can_manage_seating`),
`operator_id` and `definition.id` matching, `enrolled_create` pane
matching, and `expected_placement_event` revalidation. Adopt if warm
decoded Event rows drop from 20,000 to zero on both databases and paired
median latency improves beyond the observed `A1`/`A2` spread without
regressions.

## Conditions

Measured on 2027-01-01 on an Apple M1 Max development host with macOS
27.3 and rustc 1.101.0, using the unoptimized test profile. PostgreSQL 19
ran in a local VM with 2 CPUs and 3 GiB of memory. The run held the shared
heavy-check slot, and the one-minute load average was between 6.7 and 7.7
because other development processes stayed active.

The baseline binary contains the product code of `3047fbecc` and the
counting test (SHA-256 `05cf66a480956269e45a2babb877b9dbb18f5538ece745d133e49d0fe0947987`).
The candidate binary contains the change in the commit that records this
decision (SHA-256 `32c09e48f9b2631640e983bcd5426dff72083d729a400280a81a07e07373261c`).
It also contained two sibling changes to other entry points, measured in
the same session. Cohorts ran as `A1`, `B1`, `B2`, `A2` for each
database instead of the registered sequence, so that slow drift affects
both sides. Every cohort completed 15 of 15 samples with no exclusions.
Baseline cohorts exit with a failure by design, after printing their
samples, because the test rejects the rereads.

## Results

Times are milliseconds. Each cell gives p50 / p95 by nearest rank. With 15
samples the p95 is the slowest sample, and p99 is the same value.

| Backend | A1 | A2 | B1 | B2 |
| --- | --- | --- | --- | --- |
| SQLite | 160.8 / 174.2 | 162.2 / 174.8 | 1.21 / 1.89 | 1.21 / 1.47 |
| PostgreSQL 19 | 120.9 / 140.1 | 121.7 / 143.6 | 6.91 / 8.20 | 6.91 / 8.30 |

Each creation issued three history statements on both sides. Decoded rows
fell from 20,000 to zero. The remaining statements check for newer Events.

The [samples](derived-team-source-history-reads.tsv) have SHA-256
`caf9004c0f19ef4c4193e1ddaa83529c17b40027352c0a7f5ec02b722c7a66bf`.
Read counts do not depend on the machine. The times do.

## Decision

Adopted. Seating validation reuses the source history that the placement
check has already brought up to date under the same writer. The operator,
definition, coordinator, and pane checks are unchanged, and the counting
test covers a rejection for each of them.

## Revisit conditions

Measure again if derived Team creation regularly finds the source Team
missing from the cache.
