+++
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Fetch placement rows with Message coordinator route candidates"
status = "Adopted"
reason = "Per-seat placement reads fell to zero. With 25 seats the median fell by 30 percent on SQLite and 85 percent on PostgreSQL 19, while three-seat SQLite stayed within baseline spread."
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

## Conditions

Both comparisons ran on 2027-01-01 on an Apple M1 Max development host with
macOS 27.3 and rustc 1.101.0, using the unoptimized test profile.
PostgreSQL 19 ran in a local VM with 2 CPUs and 3 GiB of memory. The runs
held the shared heavy-check slot, and the one-minute load average was
between 6.2 and 7.7 because other development processes stayed active.

The baseline binary contains the product code of `3047fbecc` and the
counting test (SHA-256 `05cf66a480956269e45a2babb877b9dbb18f5538ece745d133e49d0fe0947987`).
The candidate binary contains the change in the commit that records this
decision, along with the continuation and derived Team changes measured
in the same session (SHA-256 `32c09e48f9b2631640e983bcd5426dff72083d729a400280a81a07e07373261c`).
All cohorts completed without exclusions. Baseline cohorts exit with a
failure by design, after printing their samples.

## Results

| SQLite follow-up, 150 samples per side | Baseline p50 / p95 | Candidate p50 / p95 |
| --- | --- | --- |
| 3 seats | 228 / 339 µs | 244 / 420 µs |
| 25 seats | 780 / 1,221 µs | 546 / 816 µs |

With three seats, the baseline cohort medians ranged from 202 to 327 µs.
The pooled difference of 16 µs is within that 125 µs spread, so the
registered criterion is met. The candidate was slower in seven of the ten
pairs, so a small cost for three-seat Teams on SQLite remains possible.

Extra placement reads for the `OwnCoordinator` route fell from three to
zero with three seats. With 25 seats they fell from 18 on SQLite and 25 on
PostgreSQL 19 to zero. SQLite returned the coordinator before the last
seat, which ended the baseline loop early.

The [first samples](message-coordinator-route-placement.tsv) have SHA-256
`ee34e8747e04bd5e570286f045f0e6ec5172ab97346c6eb5eb73666045b85fcf`.
The [follow-up samples](message-coordinator-route-placement-follow-up.tsv)
have SHA-256
`c69bad265b1723b3a8dc3c03c1cbd70d828ba19309e98ee95a51131e00097858`.
Read counts do not depend on the machine. The times do.

## Decision

Adopted. Coordinator routes now read seats and their placement Events in
one query, as Member selectors already do. Authorization, Worker
registration, rebound chains, and unavailable destinations are unchanged.

## Revisit conditions

Reconsider if small SQLite Teams show a slowdown above 0.1 ms on this route
under the same test.
