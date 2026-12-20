+++
date = "2026-12-20"
topic = "storage"
trial_kind = "wall"
title = "Reuse one Team replay within a Member write transaction"
status = "Adopted"
reason = "Both backends replayed one 20,000-Event history for each of the five prepared write cases."
revisit_when = "Repeat on both backends if the writer path regains a full history read for these operations."
+++

# Reuse one Team replay within a Member write transaction

## Preregistration

Compare Message Prepare, and fresh prepared Task create, Result, and
close where one replay can be reused within the same writer transaction.
The candidate must still verify every seat candidate. Named destinations
must pin the active name allocation. Observation, Submit, restart hold,
input lease and commit checks must retain their existing boundaries.
Reconciliation and reoffer are outside the trial.

The structural measures are Team history replay count and Event rows
returned to storage in each operation. Record the time from acquiring the
writer to the completion of the database transaction separately from those
counts. Reuse must eliminate one full history read and replay for the
applicable operation with the same decisions and durable effects. Report a
timing improvement only when the median paired reduction exceeds the
largest absolute A/A difference. Discard no completed sample with a
comparable outcome.

Use a disposable Ledger with one Team, two current seats and approximately
20,000 Events. Share the fixture and instrumentation across the baseline
and candidate storage test builds. Compare the same entry points, options,
backend and toolchain, on one Linux development runner. Run one operation
at a time and use the shared queue. The fixture tests under
`ledger::messages::tests` supply SQLite and PostgreSQL runs. Record the
actual revisions, toolchain, fixture counts and load before sampling.
Warm each arm once. For each included operation and backend take five A/A
pairs followed by ten alternating A/B pairs. Stop and keep the evidence
on a fixture, result or record mismatch. Retain the existing rejection
and concurrent writer tests in both backends.

## Conditions

The baseline uses `3872684d` with the trial instrumentation and fixture
only. The candidate is `cfc7a6cee5439ca50c71b72c3a04246714d1f862`.
The candidate build diff, relative to the preregistration commit, had
SHA-256 `155eb667b94a0f0a93f1811a0795e59be606a320082974cc17215b0cfa621349`
and matches the implementation commit. The baseline fixture patch is in
the originals. The A and B test binaries had SHA-256
`ec91dbc00274c1e4ac7b26b9f1c3034c54cb56cd00a8a39ea75f066ea6ddb8b8`
and `c0eca212d3c4e95871a42ecb546ab0b91503143aa29874173af98d19896f138b`,
respectively.

Both builds used `cargo test --locked --offline -p azami-storage --lib
--no-run`, the unoptimized test profile with incremental compilation
disabled, and Rust/Cargo 1.100.1. The runner was a Linux 7.3.6 x86-64 KVM
guest with an AMD Ryzen 9 9955HX and 32 visible CPUs (0–31). PostgreSQL
19.0 used ext4 and a local Unix socket. SQLite used a temporary file on
tmpfs. Samples ran sequentially within one shared queue slot, with no
other workload started by the trial. Other host activity was uncontrolled.
The one-minute load at sample starts ranged from 3.01 to 4.56 for SQLite
and from 2.80 to 9.30 for PostgreSQL.

Run each built Storage test binary with `--ignored --exact
ledger::messages::tests::sqlite_prepared_write_replay_trial --nocapture`
or the corresponding `postgres_prepared_write_replay_trial` name.
Use a fresh database URL in `AZAMI_REPLAY_TRIAL_SQLITE_URL` or
`AZAMI_TEST_POSTGRES_URL` with `AZAMI_TEST_POSTGRES_DISPOSABLE=1`.
Set `AZAMI_REPLAY_TRIAL_SEED=1` only for the first baseline invocation
on each disposable database. Then reuse that database in all arms. The
fixture has 20,000 Events: the Team start and two seats, two existing
Tasks and one Result, and 19,994 synthetic Message Events.

Message Prepare uses the real reservation path and refuses proof
issuance afterward. The Task cases use the prepared write methods and
refuse the final live check after projection and append. Both choices
make the operation roll back so that all pairs see the same history.
The fixture checks the selected placement, typed Task refusal, rollback
outcome, complete Event history, and absence of reservation or command
rows after the sample. The timing includes rollback, so it does not
estimate COMMIT or RPC latency.

The changed entry points are
`packages/storage/src/ledger/messages.rs:687` and
`packages/storage/src/ledger.rs:3385`. The fixture is
`packages/storage/src/ledger/messages/tests.rs:4319`.
Writer hold is recorded at completion from the same timer that
starts at lock acquisition.

## Results (2026-12-20)

Both backends completed one warm-up per arm, five A/A pairs and ten A/B
pairs per operation. In every arm the storage fixture returned the same
outcomes. Whole-history counts were identical within each condition.

| Operation | A replays / Event rows | B replays / Event rows |
| --- | ---: | ---: |
| Message Prepare, same Team by Member ID | 2 / 40,000 | 1 / 20,000 |
| Message Prepare, same Team by name | 3 / 60,000 | 1 / 20,000 |
| Prepared Task creation | 2 / 40,000 | 1 / 20,000 |
| Prepared Result | 2 / 40,000 | 1 / 20,000 |
| Prepared Task close | 2 / 40,000 | 1 / 20,000 |

Writer hold values below are in milliseconds. The paired decrease is
the median of A minus B. A/A spread is the largest absolute within-pair
difference for that operation.

| Backend | Operation | A median | B median | Paired decrease | A/A spread |
| --- | --- | ---: | ---: | ---: | ---: |
| SQLite | Message Prepare by Member ID | 1,010.43 | 601.20 | 438.16 | 232.32 |
| SQLite | Message Prepare by name | 1,627.57 | 657.20 | 909.10 | 188.55 |
| SQLite | Task creation | 1,032.68 | 613.04 | 408.54 | 302.54 |
| SQLite | Result | 1,012.85 | 664.99 | 327.11 | 302.94 |
| SQLite | Task close | 992.09 | 586.35 | 382.08 | 71.92 |
| PostgreSQL | Message Prepare by Member ID | 387.09 | 207.64 | 168.11 | 83.39 |
| PostgreSQL | Message Prepare by name | 635.95 | 192.57 | 449.27 | 449.32 |
| PostgreSQL | Task creation | 407.95 | 205.02 | 204.59 | 128.49 |
| PostgreSQL | Result | 379.08 | 193.19 | 180.49 | 559.44 |
| PostgreSQL | Task close | 379.92 | 186.47 | 193.28 | 88.28 |

The PostgreSQL timing for Message Prepare by name and Result was
inconclusive under the preregistered A/A criterion. The reduction in
Event rows and replay count held in both cases. Timing on the regular
Server was not measured.

The first candidate completed all pairs, then failed the existing
SQLite Ledger round-trip test with a stack overflow. The baseline
passed the same test. The revised prepared-write path boxes the new
placement read future and retained projection, and the round-trip test
passes with its existing stack configuration. A subsequent attempt
found identical test binaries after reusing a Cargo target across the
two checkouts. That attempt was stopped. The table uses only the full
rerun with distinct executable digests and structural checks for both
arms. The earlier samples and failure logs are retained separately.

The [sample journal](one-replay-per-member-write.tsv) contains all 320
observations from the final run, including warm-ups. Its SHA-256 is
`07145b1ebbbc5b24a6cb31e13589ad71036fafb8be59c874822b47e1e6c52782`.

## Decision

Reuse the completed seat lookup for fresh Message Prepare and reuse
the admitted Team projection for fresh prepared Task creation, Result
and close. Preserve all candidate checks. Resolve the active name
allocation for same-Team named messages and keep Submit's independent
revalidation. Check restart holds and input leases within the existing
writer. A closure that adds a Delivery abandonment applies that Event
to the projection before closing the Task. No persistent cache, Ledger
format, or RPC change is involved.

Run this trial again if a new prepared write repeats a history read or
if a production writer-hold measurement needs to explain a remaining
delay. A production follow-up would need the actual history mix and
commit path.

## Verification and cleanup

The revised candidate passed 73 ordinary Storage tests (38 ignored)
and four selected PostgreSQL Storage contracts for Message storage,
Member discovery, continuation, and same-pane reconnect. The standalone
`managed_restart` name filter selected zero tests. Clippy passed for
all Storage targets with warnings denied after correcting two fixture
assertion lints found on the first attempt.

The three existing shared-entry CLI tests for uncertain Message Submit,
Task write dispatch and reconciliation, and Task completion passed on
SQLite and PostgreSQL (six executions). The full workspace check was
outside this trial.

The restricted originals contain the full measurement and verification
logs, both patch fingerprints, the baseline fixture patch, and the
discarded attempts. Ask the project maintainers for access using the
evidence manifest SHA-256
`552edbc8333054892a15baa10514e01aa6ce20536a73bfd51326065aced7a634`.
The disposable PostgreSQL clusters were stopped. The trial build
targets, database directories, and baseline checkout were removed
after the original evidence was verified.
