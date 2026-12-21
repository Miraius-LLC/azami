+++
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Use current seats for Message routing"
status = "Adopted"
reason = "On the retained SQLite Ledger fixture, Message preparation reads two exact Events for a Member address and four for a Team name instead of replaying 20,000 Events. Task Result writes and valid Delivery reservations still replay the relevant Team."
+++

# Current seat reads on the Ledger writer

## Preregistration

Count Event rows fetched for replay while holding the writer, then count
individual Event lookups separately. Use the fixed 20,000-Event retained
Ledger fixture at baseline `51740d1b`. Compare two serial baseline calls
per entry point with two serial candidate calls on the same database.
Adopt when current-seat selection and command outcomes agree and normal
Message preparation stops replaying Team history. Retain errors and
report paths whose row count is unmeasured. Wall time is outside this trial.

Use the existing `prepared_write_replays_history_once` fixtures in
`packages/storage/src/ledger/messages/tests.rs`. On the baseline, seed a
disposable Ledger with `AZAMI_REPLAY_FIXTURE_SEED=1` once. Run the same
ignored test without that variable for the second baseline and both
candidate samples. Each probe rolls back its proposed write. For the
Delivery example, run `sqlite_idle_message_notice_replays` with
`AZAMI_NOTICE_EXPECTED_REPLAYS=candidate`. Its new reservation cases use
the existing 6,300-Event notice fixture.

## Conditions

- Baseline `51740d1b1f23139de9a47366d065628e562dc0b2`, candidate
  `dfc77617065f0015837714fa6cd75dd734dde104`. The candidate backports
  the shared seat projection from `f8ba8be6` to the retained Ledger.
- SQLite used a disposable file on an Apple M5 Pro, Darwin 27.3.0,
  locked Rust 1.100.1 and the Cargo test profile with debug info disabled.
  One serial probe ran through the shared check queue. CPU range,
  neighboring workloads, load and executable digests were unmeasured.
- The metric is Event rows returned to storage for replay or exact Event
  lookup. Index probes, other table rows and SQL engine I/O are outside
  that count. The results characterize this fixture independently of
  elapsed time or production throughput.

## Results

The two SQLite repetitions agreed for each preparation and append path.
The two failed checks in the first implementation attempt expected replay
for multi-Team selection and automatic startup migration past the old
schema. The reviewed test cases now require the same Team selection
without replay and an explicit upgrade before startup.

| Operation and boundary | Earlier Event rows in writer | Candidate Event rows in writer |
| --- | ---: | ---: |
| Member-addressed Message Prepare | 20,000 measured | 2 exact Events measured |
| Team-name-addressed Message Prepare | 20,000 measured | 4 exact Events measured |
| Task create, Result and Task close append | 20,000 each measured | 20,000 each measured |
| Task read, explicit wait, Task create and Result Prepare | One selected Team replay per scope resolution, from code | 0 in the writer, verified by completing scope selection while a writer lock is held. The history is read in a read-only snapshot. |
| Delivery reserve, stale session | One Team replay, from code | 0 measured |
| Delivery reserve, current session | One Team replay, from code | 6,300 measured |

Message read checks the current sender or recipient placement by exact
binding and placement Event. The Prepare path still uses a read-only
snapshot for authority. The full Message read and live wait sequences
were verified for behavior, without an aggregate Event-row measurement.
Ordinary new Message submissions use current seats and the minimum
routing Events. A replay of an existing Message result may still rebuild
notice state from the relevant Team. Announcement preparation may still
read history for coordinator authority and recipient selection.

The current Delivery reservation still needs the Delivery's retry,
generation and admission state, while Task and Result append still
validate the current work state. The current-seat table does not contain
these facts.

The [normalized SQLite sample output](fixtures/current-seat-writer-reads/sqlite.txt)
has SHA-256
`5656e2ffd7b73aea23039f37338d4413aa9ec46619594bb242c47dad204a1393`.

## Decision

Use the shared seat projection for current binding checks. For retained
Ledgers, SQLite 0020 and PostgreSQL 0016 build the projection once from
seating Events and maintain it in the same transaction as each seat
change. Apply the migration explicitly. The Event format and minimum
Server generation stay the same. Keep a verified backup and confirm the
migration and restore on an isolated copy before operating on an
existing deployment. The live Ledger was not used in this trial.

## Revisit conditions

Use the same row counters if recorded Message reconciliation, current
Delivery reservation or Task append continues to occupy the writer.
Preserve the authorization, retry and receipt outcomes when replacing
their history reads.
