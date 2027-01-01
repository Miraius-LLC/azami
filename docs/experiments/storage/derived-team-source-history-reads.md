+++
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Reuse committed source Team history when creating a derived Team"
status = "In progress"
reason = "Preregistered comparison of writer-held source Team history reads during derived Team creation on SQLite and PostgreSQL 19."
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
