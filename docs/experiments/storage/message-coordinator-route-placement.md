+++
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Fetch placement rows with Message coordinator route candidates"
status = "In progress"
reason = "Preregistered comparison of per-seat placement lookups when resolving a Team coordinator Message destination on SQLite and PostgreSQL 19."
+++

# Message coordinator route placement rows

## Preregistration

Resolve `MessageRoute::OwnCoordinator` through `projected_destination`
(`packages/storage/src/ledger/messages.rs:523`) with three and 25
ordinary current seats (coordinator seated last) on isolated SQLite and
PostgreSQL 19 Ledgers.

Run two baseline cohorts (`A1`, `A2`) and two candidate cohorts (`B1`,
`B2`) per database on the same Apple Silicon macOS development host,
one cohort at a time. Each cohort takes two warm-ups and 15 timed
lookups inside an existing read transaction for three and 25 seats, and
counts point placement reads beyond the single `READ_MESSAGE_TEAM_START`
lookup.

Preserve coordinator discovery, cross-Team `MessageRoute::TeamCoordinator`
authorization and resolution, active Worker registration verification,
rebound chain resolution, and `DestinationUnavailable` when no
coordinator is seated. Adopt if extra per-seat placement reads fall from
three and 25 to zero on both databases without worsening median latency
relative to `A1`/`A2`.
