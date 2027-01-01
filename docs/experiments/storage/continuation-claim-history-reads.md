+++
date = "2027-01-01"
topic = "storage"
trial_kind = "latency"
title = "Reuse committed Team histories during continuation claims"
status = "Adopted"
reason = "Warm claims decoded no committed Events instead of about 120,000, and the median total fell from at least 815 ms to at most 53 ms on both backends."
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

| Backend | Phase | A1 | A2 | B1 | B2 |
| --- | --- | --- | --- | --- | --- |
| SQLite | Plan | 285.3 / 372.1 | 276.4 / 329.1 | 0.33 / 0.45 | 0.31 / 0.47 |
| SQLite | Commit | 625.1 / 709.0 | 608.6 / 645.2 | 4.84 / 7.17 | 5.03 / 7.11 |
| SQLite | Total | 940.8 / 996.0 | 884.5 / 955.7 | 5.18 / 7.47 | 5.31 / 7.57 |
| PostgreSQL 19 | Plan | 263.8 / 271.4 | 261.5 / 279.1 | 2.83 / 3.91 | 2.85 / 4.19 |
| PostgreSQL 19 | Commit | 549.9 / 586.8 | 549.8 / 585.0 | 49.4 / 70.1 | 48.0 / 74.2 |
| PostgreSQL 19 | Total | 815.6 / 853.9 | 815.1 / 854.1 | 52.2 / 73.5 | 50.5 / 76.9 |

| Reads per continuation | Baseline | Candidate |
| --- | --- | --- |
| Plan history statements / decoded rows | 1 / about 40,000 | 0 / 0 |
| Commit history statements / decoded rows | 3 / about 80,000 | 2 / 0 |

The back-to-back check expected two new Events in total before the
candidate ran. The correct count is four, because a claim appends a rebind
and a coordinator notice in each of the two Teams. The test now requires
the plan to read those four rows and the commit to read none.

The [samples](continuation-claim-history-reads.tsv) have SHA-256
`03eec082867e0ca2462a69aea01ead7d2aaa3c1dd5ebd33430b79f50d0d3c317`.
Read counts do not depend on the machine. The times do.

## Decision

Adopted. Planning takes its Teams and their latest sequences from the
current-seat projection and uses the committed history cache. The commit
repeats the plan under the writer and checks each Team once for newer
Events before it moves the seat. A cold cache still reads the full history.
Authentication, lineage order, stale-plan rejection, and outcomes
are unchanged.

### Correction on 2027-01-01

The adopted change made planning reserve one of the two shared replay slots.
While two larger reads held them, a plan could outlast the two seconds that a
Worker waits, and the seat stayed on the previous conversation. Planning no
longer waits for a slot. A test holds both slots and requires the plan to
finish. It timed out before the correction.

One cohort of 15 samples with the same fixture, after the correction, kept the
read counts of the candidate. Times are milliseconds at p50.

| Backend | Plan | Commit | Total |
| --- | --- | --- | --- |
| SQLite | 0.44 | 6.58 | 7.02 |
| PostgreSQL 19 | 3.07 | 52.0 | 55.1 |

The load average was 11.6, higher than in the original cohorts. The plan and
commit columns belong to the sample with the median total.

## Revisit conditions

Measure again if a continuation regularly finds its Teams missing from the
cache.
