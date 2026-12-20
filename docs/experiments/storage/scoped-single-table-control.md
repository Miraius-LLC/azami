+++
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Count Event rows in the scoped single-table control"
status = "Adopted"
reason = "Both backends returned 5,000 instead of 20,000 rows for the scoped operations."
revisit_when = "Measure complete committed operations against the split schema using the same scoped single-table control."
+++

# Count Event rows in the scoped single-table control

The scoped control is outside develop.

The scoped implementation is recorded at `8f8c561d`. Target: `packages/storage/src/ledger/messages/tests.rs:4409` in that revision. Host, CPU range, co-located activity and load: No machine conditions recorded. A/A spread and latency: Not measured. Original output and SHA-256: Unverified.

## Preregistration

Use `04d31daf` for the full-history reference. That revision reuses a
Team projection within a transaction wherever possible. The candidate
keeps the same table, indexes, RPCs, commit boundaries, and responses.
It excludes known Delivery evidence versions in SQL for decisions
that depend on Team facts. Current Message notice outcomes select the
recipient's particular notice. A rebound notice can depend on its
predecessor and keeps complete replay, as do Task reoffers and actions
that need unresolved input across Deliveries.

Run the existing `prepared_write_replay_trial` fixture with SQLite and
PostgreSQL 19 on a single shared check ticket. Set
`AZAMI_REPLAY_TRIAL_SEED=1` with a fresh database. Seed one Team with
20,000 Events, two seats, two Tasks, a Result, and unrelated Message
notice registrations. The earlier fixture contained 19,994 Message
facts and did not exercise omission of Delivery evidence.

Count rows returned to replay. Use the complete history of the same
fixture as the pre-filter row count for an operation that already read
the Team once. Count the scoped query's input at the replay boundary.
For seat discovery require the same seat. Use existing Message Prepare
and the prepared Task and Report entry points. Reject Message Submit
at the second observation check so it reaches the write and can roll
back. Assert the history, preparations and Command ranges have the
expected contents after the samples. Apply the cross-Team Message
contract from Stage 1 to the verification checkout and run it on both
backends. Keep close in the fixture as a full-replay comparison.

Run the operations one at a time. Capture row counts, observable
outcomes, backend versions and exits. These structural counts are
independent of timing variance. The fixture does not establish a
latency improvement, transferred byte counts, commit cost, or WAL
budget. The split comparison requires separately registered end-to-end
samples and the same scoped single-table control.

## Results

Both backends returned the same row counts. Each reported one Team
replay for each sample. The full-history reference is the complete
ordered read of the same fixture. The previous implementation read
that complete history once per sampled phase after duplicate replay
was removed. The trial uses a named destination on the same Team.

| Operation | SQLite rows, full → scoped | PostgreSQL 19 rows, full → scoped |
| --- | ---: | ---: |
| Seat discovery | 20,000 → 5,000 | 20,000 → 5,000 |
| Message Prepare by Member ID | 20,000 → 5,000 | 20,000 → 5,000 |
| Message Prepare by Team name | 20,000 → 5,000 | 20,000 → 5,000 |
| Message Submit, new Message | 20,000 → 5,000 | 20,000 → 5,000 |
| Prepared Task creation | 20,000 → 5,000 | 20,000 → 5,000 |
| Prepared Result | 20,000 → 5,000 | 20,000 → 5,000 |
| Prepared Task close | 20,000 → 20,000 | 20,000 → 20,000 |

The two fixture tests passed with exit 0. These are rows returned to
replay. They do not bound the number of database index or heap entries
examined by the filter. Use the scoped implementation as the control
for the split comparison, including the retained full-replay cases.

## Decision

Adopt the scoped single-table fixture as the control for the split comparison.

## Verification

The first full workspace check passed all 1,410 ordinary tests, then
stopped at the PostgreSQL inventory check. The baseline included three
opt-in SQLite trials without entries in the non-PostgreSQL exclusion
list. Register their exact test identities; the PostgreSQL selector and
functional assertions stay the same.

The Stage 1 cross-Team contract was applied to the disposable verification
checkout for both backends. The Message storage tests passed with the
extra case, including exact resubmission and lookup after a late Receipt.

The final workspace run passed 1,410 ordinary tests. PostgreSQL 19
passed 76 of 79 cases. One owned-entry test was rejected as
`ReaderIncompatible` while sharing the default database. It passed
when rerun alone on a clean database. The two CLI cases
`postgres_coordinator_retries_role_additions` and
`postgres_coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes`
overflowed their test threads on both the candidate and the unmodified
`04d31daf` baseline. The scoped row trials passed again on both
backends after these checks.

The baseline CLI fixture also confirmed that prepared Report submission
already uses 13 statements and two transactions after same-transaction
replay reuse. The exact candidate assertion now requires 13 statements,
and the PostgreSQL round-trip budget case passed. Keep the three
PostgreSQL performance trials outside the automatic PostgreSQL
contract selection. They seed their own histories or require a seeded
fixture, so running them against the shared test database mixed their
data with other cases. They remain explicitly runnable.

## Revisit conditions

Measure complete committed operations against the split schema using the
same scoped single-table control and both backends.
