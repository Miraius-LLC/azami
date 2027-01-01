+++
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Reuse committed Team histories during continuation claims"
status = "In progress"
reason = "Preregistered comparison of continuation planning and writer-held commit history reads on SQLite and PostgreSQL 19."
+++

# Continuation claim history reads

## Preregistration

Baseline `3047fbecca1d3fe0c17c044d04006ef48e4f1ffa`. Compare
`Storage::plan_continuation` and `Storage::commit_continuation` in
`packages/storage/src/ledger/continuation.rs` when one foreground seat
holds active placements in two Teams with 20,000 committed Events each
(40,000 Events total) on isolated SQLite and PostgreSQL 19 Ledgers.

Run two baseline cohorts (`A1`, `A2`) and two candidate cohorts (`B1`,
`B2`) per database on the same Apple Silicon macOS development host,
one cohort at a time. Each cohort seeds a fresh two-Team Ledger, warms
`writer_histories`, runs two untimed warm-up continuations, and records
15 timed warm session continuations (re-warming the newly appended
`MemberRebound` suffix outside the timed window before each sample so
every sample starts with an up-to-date committed cache).

Primary metrics are history SQL statements and decoded Event rows in
`plan_continuation` and under the Ledger writer lock in
`commit_continuation`, paired with p50, p95, and p99 wall time in
microseconds (tail estimates from 15 samples per cohort are
descriptive). Preserve Worker authentication, lineage order checks,
stale-plan rejection (`SeatBindingChanged`), `ContinuationOutcome`
contents, and back-to-back incremental suffix reads. Adopt if
decoded Event rows drop to zero in both phases, planning issues no
history statement, and the commit issues only one suffix check per Team
on SQLite and PostgreSQL 19 and paired median latency improves beyond
the observed `A1`/`A2` spread without regressions.

The commit criterion originally required zero statements. It was
corrected on 2027-01-01 before any timing was taken, because the writer
must check a cached history for newer Events.
