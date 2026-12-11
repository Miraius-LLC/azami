# Report recovery across Server replacement

## Preregistered protocol

Registered on 2026-12-12 before collecting samples. Compare
`099f1489a30fb1bdb0d52b5dfaa962bcfccd6a51` (A) and
`5e929567fedc28b08249ecc53005b4f51c9c7848` (B) to measure whether the
single Report deadline changes successful recovery across Server
replacement. Limit the comparison to the shared scenario in
`member_report_contract` in `apps/azami/tests/cli_smoke.rs`.

Use the existing CLI fixture and deterministic proxy to lose a committed
Report reply, take the old Server offline, start its replacement, then
restore the Worker. Use the same Report body, command ID, client deadline,
and Worker reconnect trigger in both cohorts. Start the timer when the
fixture observes the lost response and capture replacement Server
availability, Worker readiness, and successful CLI completion on the
same monotonic clock. Report total recovery time and the interval after
both Server and Worker are available. Compare the CLI result and count
of committed matching Reports. Require one persisted Report per invocation.

Run locked release builds on dev with separate disposable SQLite and
PostgreSQL 19 ledgers. Run three A/A pairs and four A/B pairs per backend
with alternating order and one CLI fixture at a time. Run one SQLite
pair on mini and report it separately. Use the same low load condition as
the [Delivery recovery experiment](idle-delivery-recovery-cost.md).
Record exact commands, workload digest, build hashes, time budgets, OS,
CPU, database version, and host load in the run manifest. Retain all
failures and distinguish unavailable Server or Worker time from the time
after recovery became possible. Compare medians, paired deltas, and A/A
spread. Investigate a paired median increase of at least 100 ms after
availability if it exceeds the largest A/A difference. Treat inconsistent
Report identity, a duplicate, or a different CLI outcome as a behavior
failure requiring investigation before comparing elapsed times.
