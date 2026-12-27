# Run lifecycle replay on one host

This fixture checks whether the application can recover a Run after a
caller loses an Assignment command reply. It covers the local SQLite and
application portion of the [single-host acceptance exercise](../../roadmap/v0-0-2.md#v002-live-session-checks).

Run the fixture from the repository root at the revision containing this record:

```sh
cargo test --locked -p azami-application --test run_lifecycle \
  reopens_the_run_and_retries_commands_after_losing_the_assignment_reply
```

The test uses a temporary, file-backed SQLite ledger and synthetic
coordinator and reviewer bindings. It seats both Members and commits an
Assignment, discards the reply, and opens the same ledger again. The
replayed Run retains its ID, the target binding, and the Assignment. The
retry returns the original sequence and the event history stays identical.

The reviewer then records a result. Ending the Run while its Assignment is
open returns `RunHasOpenAssignments`. The fixture records Assignment
closure directly in the ledger before ending the Run. A second reopen
recovers the ended Run and closed Assignment. Retrying Report and End
returns the original results and leaves the terminal history intact.

## Evidence still needed on a live host

| Verification area | Evidence still needed |
| --- | --- |
| Restart after Worker handoff | Worker reconnection, the original Delivery ID, submission count, Receipt persistence, and agent hook evidence. |
| Recover interrupted Delivery | No-input recovery, confirmed handoff reconciliation, and inconclusive handoff without resubmission. |
| Defer ineligible routes | The recorded route reason, durable coordinator notice, and zero Herdr text and submit calls. |
| Continue Integration | Shipper handoff after coordinator acceptance, Git work after restart, and verification by a second authorized client. |

Live Delivery checks depend on the write RPCs from
[expose-formation-cli](../../../openspec/changes/archive/2026-12-24-expose-formation-cli/tasks.md)
and the dispatch, Worker handoff, and durable Receipts from
[add-message-delivery](../../../openspec/changes/archive/2026-12-27-add-message-delivery/tasks.md).
Integration verification depends on coordinator acceptance, Shipper handoff, and outcome
recording from
[record-manual-integration](../../../openspec/changes/archive/2026-12-15-record-manual-integration/tasks.md).
[Run lifecycle task 7.3.2](../../../openspec/changes/archive/2026-12-24-establish-formation-run-lifecycle/tasks.md#7-candidate-and-run-completion)
tracks the Delivery fence.
[Manual Integration task 2.5](../../../openspec/changes/archive/2026-12-15-record-manual-integration/tasks.md#2-verify-and-record-manual-integration)
tracks atomic Integration admission and its Run end boundary.

The fixture drops only the application reply. Live Delivery, Delivery
fencing, and Integration remain unverified. Latency was not measured.
