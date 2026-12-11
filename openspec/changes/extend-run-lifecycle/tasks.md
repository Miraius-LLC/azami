## Prerequisite

- [ ] Apply the main spec updates from `formation-toml`, then `add-shared-config`, and from `establish-formation-run-lifecycle` before archiving this change.

## 1. Shared application and seating

- [x] 1.1 Create `packages/application` in v0.0.2 for the shared lifecycle operations used by server entry points serving CLI and picker clients.

The MCP lifecycle entry points from task 1.1a moved to
[MCP tools task 2.1](../define-mcp-tools/tasks.md#2-serve-the-phase-1-tools).

- [x] 1.2 Implement atomic initial seating and apply-plan commands with authenticated Operator and Member identities, per-seat observation checks, explicit transfers and reseats, and scoped seating-plan revisions. Exercise the Member identity boundary with test inputs.
- [x] 1.2.1 Exercise seating with issued Member tokens, verified bindings, and repository authorization in a server integration test.
- [x] 1.3 Add codecs starting at schema version 1 per new Event kind. Record Run start and end provenance and the resolved communication tag. Record the tagged actor for each new seat, including initial seating, and replay historical seating without rewriting it. Implement automatic registry activation and admission checks while retaining existing v1 fixtures.
- [x] 1.4 Exercise replay, command retries, plan failures, swaps, and final seating invariants. Make start, apply-plan, and session observation available in the application independently of Delivery results and candidate Events.

The popup integration from task 1.4.1 moved to
[Herdr picker tasks 1.2 and 1.3](../add-herdr-formation-picker/tasks.md#1-connect-the-picker-to-formation-runs).

## 2. Candidate and Run completion

- [x] 2.3 Add ledger commands to record tagged Run termination and to write Assignments and reports against an expected Member seat binding. Check the binding and open Assignments in the write transaction.
- [x] 2.3.1 Connect the Assignment, Report, and Run termination ledger commands to the shared authorization policy in the application layer.
- [x] 2.3.2 Fence old Deliveries with a one-time input admission and verify terminal and unresolved-input cases.

Integration admission from task 2.3.2a moved to [manual Integration task 2.5](../record-manual-integration/tasks.md#2-verify-and-record-manual-integration).

- [x] 2.3.2g Retain accepted hook Receipts through subscription disconnects and resume pending submissions with their original command IDs after reconnecting.
- [x] 2.3.3 Store bounded report bodies separately from replay facts. Gate the versioned Event payload on reader capability, preserve metadata-only reports, and expose available content to authorized Assignment report readers. Stop serving report text after 30 days and purge it without changing replay or retry results.

## 3. Failure handling and verification

- [x] 3.1 Expose stable typed failures with actionable commands in CLI terminal and JSON output. Update the shared CLI failure classification.
- [x] 3.2 Verify configuration and adapter boundaries with provider-neutral session fixtures.
- [x] 3.2.1 Expose Operator input abandonment with a required reason, show the server deadline on an early rejection, and mark Receipts recorded after Run end in CLI status.
- [x] 3.4 Run the [SQLite replay fixture](../../../docs/experiments/formation/run-lifecycle-replay.md) for the ledger and application portion of single-host acceptance. Reopen the ledger after losing an Assignment reply and verify that command retries preserve the recorded result without appending another Event.
- [ ] 3.4.1 Use the [shared single-host acceptance](../../../docs/roadmap/v0-0-2.md#v002-live-session-checks)
  for interrupted Delivery, Receipt reconciliation, and deferral. The
  [isolated recovery retest](../../../docs/experiments/formation/single-host-acceptance.md#isolated-recovery-retest-at-11179531)
  records the four SQLite recovery cases. The Git
  Integration acceptance portion moved to manual Integration task 2.5.

Controlled measurements from task 3.3 moved to the
[Run lifecycle measurement plan](../measure-formation-workflow/tasks.md#5-measure-run-lifecycle).

## Deferred after v0.0.2
- [ ] 2.3.2b (Post-release compatibility) Preserve Worker heartbeats during Delivery deferral when the peer lacks input admission.
- [ ] 2.3.2c (Post-release observability) Let shared client callers recover the unresolved Delivery ID from a typed closure rejection.
- [ ] 2.3.2d (Post-release Worker shutdown) Finish reading already accepted local hook connections before disconnecting.
- [ ] 2.3.2e (Post-release concurrency) Isolate Worker heartbeat processing from other Nodes waiting for the Delivery writer.
- [ ] 2.3.2f (Post-release reader registry) Keep reader codec gating conservative when the database wall clock jumps forward.
- [ ] 2.3.2h (Post-release reader compatibility) Hold terminal Run Receipts while the reader registry blocks the event version, and continue heartbeats and unrelated Receipt processing.

### v0.0.3 Receipt durability

- [ ] 2.3.2i Implement [Worker hook Receipt durability](design.md#v003-worker-hook-receipt-durability) after 2.3.2h and reuse its refusal classification. Persist validated hook Receipts in a bounded local queue with one file per pending Receipt. After a Worker process restart, replay the original command ID and evidence. Verify crash boundaries, deduplication, corruption handling, and progress for unrelated Receipts. If evidence is unavailable, leave the outcome unknown without repeating native input.

Former task 1.5 (Shipper declaration, start/replay, and host workflow
validation) moved to
[repository shipping policy task 1.2](../configure-repository-shipping-policy/tasks.md#1-wire-formation-policy-inputs).
The remaining Candidate and Integration work from tasks 2.1, 2.2, 2.4,
and 2.1a belongs to [manual Integration](../record-manual-integration/tasks.md).
