+++
date = "2026-12-30"
topic = "storage"
trial_kind = "latency"
title = "Fetch placement rows with Message role candidates"
status = "Adopted"
reason = "With 25 seats, per-seat placement reads fell from 25 to zero. The median role lookup fell from 0.834 to 0.428 ms on SQLite and from 7.177 to 1.046 ms on PostgreSQL 19."
+++

# Message role selection and placement rows

## Preregistration

Resolve a role through the production Message selector with three and
25 ordinary current seats on SQLite and PostgreSQL. Use a role selector
that matches no exact Member ID. Take seven samples for each combination
and count the point placement reads in the selection. Adopt a joined
projection if it eliminates the extra placement queries, preserves the
selected Member, and does not worsen median latency in the fixtures.

## Conditions

Target the role fallback in `member_selector` in
`packages/storage/src/ledger/messages.rs`. The product baseline is
`a2d9ea0ebdb85d02a82e0c52c16303d46bf06137`. The baseline probe
revision is `b3a897e9fc81fab7d206cfcbb133404169b8e419`. The candidate probe is `9e3c4014b9c83ec8cdf96b5ace1e3aaeaad1ab61`.

Both revisions ran on an arm64 macOS development host with an unoptimized
Rust test profile. PostgreSQL 19.0 ran in a disposable two-vCPU, 3 GiB
VM on loopback. SQLite used a disposable local file. Shared host
activity was allowed. Times include selector processing and database
statements inside the existing read transaction, excluding transaction
setup and finish. Neither cohort used rebound chains.

## Results

| Backend | Seats | Baseline median | Candidate median | Baseline extra reads | Candidate extra reads |
| --- | ---: | ---: | ---: | ---: | ---: |
| SQLite | 3 | 0.196 ms | 0.164 ms | 3 | 0 |
| SQLite | 25 | 0.834 ms | 0.428 ms | 25 | 0 |
| PostgreSQL 19 | 3 | 1.600 ms | 0.739 ms | 3 | 0 |
| PostgreSQL 19 | 25 | 7.177 ms | 1.046 ms | 25 | 0 |

These are seven repetitions per cohort within one test process. For 25
seats, the SQLite range changed from 0.814–0.857 to 0.416–0.456 ms and
the PostgreSQL range changed from 5.939–7.619 to 0.931–1.450 ms. Both
baseline regressions failed on the extra point reads. Both candidate
regressions passed and selected the same Member.

[Raw probe samples](message-role-selection-placement.tsv), SHA-256
`e0d498ecc383e948fe324ce190fc01dcdb8aed2f20c488cdb3c8273d4f7caf0b`.

## Decision

Adopt the existing seat-with-placement projection for the role selector.
The exact Member ID path still runs first. The unchanged role decoder
follows previous placement Events for rebounds and reports unusable
placement records as before. The per-seat reduction for ordinary
placements is independent of the host, while round-trip costs vary.

## Revisit conditions

Measure a separate rebound-chain fixture if those lookups dominate
observed role-selection latency after the ordinary placement join.
