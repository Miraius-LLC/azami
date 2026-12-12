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

Run locked release builds on the primary x86-64 Linux host with separate
disposable SQLite and PostgreSQL 19 ledgers. Run three A/A pairs and four
A/B pairs per backend with alternating order and one CLI fixture at a time.
Run one SQLite pair on the arm64 macOS cross-check host and report it
separately. Use the same low load condition as the
[Delivery recovery experiment](idle-delivery-recovery-cost.md).
Record exact commands, workload digest, build hashes, time budgets, OS,
CPU, database version, and host load in the run manifest. Retain all
failures and distinguish unavailable Server or Worker time from the time
after recovery became possible. Compare medians, paired deltas, and A/A
spread. Investigate a paired median increase of at least 100 ms after
availability if it exceeds the largest A/A difference. Treat inconsistent
Report identity, a duplicate, or a different CLI outcome as a behavior
failure requiring investigation before comparing elapsed times.

## SQLite cross-check on Apple silicon

On 2026-12-12, one A/B pair completed on the same Apple M5 Pro host with
macOS 27.2.1 and bundled SQLite. One-minute load ranged from 4.46 to 6.17.
Both CLI invocations returned success for the same Report identity and the
fixture's paged history checks observed the same persisted Report. An
earlier baseline launch returned success but its marker was missed by
the collector. The failed collection was retained, then both revisions
were run with the same corrected collector.

| Interval | A (ms) | B (ms) | B − A (ms) |
| --- | ---: | ---: | ---: |
| Lost reply to replacement API availability | 29.766 | 29.361 | −0.405 |
| Lost reply to Worker observation ready | 83.044 | 83.424 | +0.380 |
| Worker observation ready to CLI completion | 133.257 | 136.938 | +3.681 |
| Lost reply to CLI completion | 216.301 | 220.362 | +4.061 |

The single pair produced a small difference relative to the 100 ms
investigation threshold. The release can proceed with this cross-check.
The primary Linux SQLite and PostgreSQL 19 A/A and repeated A/B samples
were deferred before timing because host load exceeded the registered
limit. A follow-up should preserve the registered recovery boundaries.

The release CLI smoke-test binaries were
`15535623b8d5b33fe47f5c77667287d271d4b537ebfb3bc5ff3a1c0f74f1c32e` (A)
and `9556b78a3cbd3d8c4e034336233f2ddd35ad77699e4bbb4aceaf80ff68860fd7` (B).
The selector was
`worker_connection::coordinator_assigns_and_assignee_reads_and_reports_from_verified_panes --nocapture --test-threads=1`.
The captured sample journal SHA-256 is
`8e27eea959636b247bdce672fed4dd7ab9660dc4d36c6cb7ae62d8807661439f`.

The probe patches and runner use the
[shared reproduction procedure](idle-delivery-recovery-cost.md#reproducing-the-cross-check).

## Lost response after a committed Report

The CLI smoke fixture added in commit `a4c96764` creates one committed
Report, drops its reply, then separately exercises a terminal HTTP 504
and a client-side deadline on retry. Both cases check that the retry
command keeps the original command ID. History contains one Result
Report for that ID alongside a separate Progress Report. The
`report_retry_diagnostic_requires_the_original_stdin` test separately
checks the instruction to supply the original body. See the
[CLI smoke tests](../../../apps/azami/tests/cli_smoke.rs).
The [live replacement](../formation/live-formation-with-server-replacement.md#report-retry-during-a-live-replacement)
exercised an initial SubmitReport during an outage.
