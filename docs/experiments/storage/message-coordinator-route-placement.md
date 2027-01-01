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

## First comparison

The cohorts ran as `A1`, `B1`, `B2`, `A2` on 2027-01-01 with 15 samples
each. Extra placement reads fell to zero everywhere. Median times are
microseconds:

| Backend | Seats | A1 | A2 | B1 | B2 |
| --- | --- | --- | --- | --- | --- |
| SQLite | 3 | 201 | 206 | 217 | 258 |
| SQLite | 25 | 733 | 685 | 477 | 475 |
| PostgreSQL 19 | 3 | 2,959 | 2,826 | 1,654 | 1,663 |
| PostgreSQL 19 | 25 | 13,660 | 12,758 | 1,772 | 1,859 |

SQLite with three seats missed the registered latency criterion.

### Registered follow-up

Before deciding, run ten more pairs of SQLite cohorts with the same
binaries, 15 samples per cohort, alternating AB and BA. Pool 150 samples
per side and team size. The criterion stays the same: with three seats, the
candidate's pooled median must not exceed the baseline's pooled median by
more than the spread between the ten baseline cohort medians. If it does,
revert the product change and decline it. Run the follow-up once.
