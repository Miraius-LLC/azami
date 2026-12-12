# Tasks

## Prerequisites

- [ ] Apply the main spec updates from `formation-toml`, then
  `add-shared-config`, before archiving this change.

## 1. Formation rules and persistence

- [x] 1.1 Add TOML Formation parsing and validation. Prove that a valid
  definition preserves its Roles and that malformed input and unknown keys
  return a source location.
- [x] 1.2 Add the pure Run, seating, and Assignment transition rules. Unit
  test cross-Run targets, missing acceptance criteria, read-only scope,
  acknowledgment, reporting without closure, and the coordinator's closure
  decision. Test handover authority and reconstruction of the same Assignment
  and report history.
- [ ] 1.3 Add adapter migrations and transactional Event, content, projection,
  and command-outcome persistence. Test fresh and upgraded SQLite databases,
  rollback of a failed write, and delivery of the original outcome when a
  committed command is retried.

## 2. Run start and Member seating

- [ ] 2.1 Expose Run start and lookup through the application, server,
  and CLI. Test that the CLI returns one stable Run ID and all three start
  version facts, and that an invalid Formation creates no Run.
- [x] 2.2 Connect enrolled Workers to the server over the shared protocol.
  Test the outbound handshake, one resource report per handshake, and
  availability of the delivery stream and unary receipt calls using
  scoped credentials.
- [ ] 2.3 Use the bundled Herdr integration to attach Members to existing
  Claude Code and Codex sessions. Exercise seating from two Nodes and
  verify the recorded Role, provider, model, version, Node, and pane facts,
  including rejection of an unavailable session.
  - [x] 2.3.1 Exchange two seated Members' Roles in one Operator CLI plan.
    Keep their Member and session identities and reject an addition that
    reuses a vacated Member ID.

## 3. Assignment delivery, reporting, and closure

- [x] 3.1 Implement Assignment creation and dispatch from the coordinator.
  Verify that a valid request records one Assignment and one Delivery
  to the seated Member, and that invalid and duplicate requests produce
  no additional Delivery.
- [ ] 3.2 Implement the Worker's pane handoff and agent-side receipt
  correlation. Verify the three Receipt stages and their sources and
  exercise a screen-only observation that leaves agent acceptance unresolved.
- [ ] 3.3 Implement the Member's acknowledgment and progress and result
  reports. Verify their separate Events, visibility to the coordinator, and
  idempotent retry of a report after a lost response.
- [x] 3.4 Implement coordinator closure through the same server API and
  CLI. Verify that closure updates the projection, retains earlier evidence,
  and rejects a caller without the coordinator's authority.
  - [x] 3.4.1 Expose result acceptance through the server and shared client.
    Verify coordinator authority, matching retries, and Run end ordering.
  - [x] 3.4.2 Expose closure in the CLI and verify the coordinator workflow.

Task 3.5 moved to [manual Integration tasks 1.1 and 1.4](../record-manual-integration/tasks.md#1-resolve-candidate-policy-and-authorize-handoff),
which retain the fixed revisions, review evidence, authorized reads, and
unchanged repository refs. The v0.0.2 result-only workflow retains
coordinator visibility of Member reports in tasks 3.3 and 4.1.

## 4. Observation and recovery

- [ ] 4.1 Expose Run state and history to independently connected clients.
  Compare their views from Run start through closure. Rebuild the SQLite
  projections from the same Events and repeat the comparison after eligible
  report bodies expire.
- [ ] 4.2 Add ledger-backed Delivery reconciliation. Use the
  [shared single-host acceptance](../../../docs/roadmap/v0-0-2.md#v002-live-session-checks) for v0.0.2 evidence.
  In ledger fixtures, restart a Worker after a native handoff with no pane
  Receipt and verify that replay preserves the identity and recorded
  stages. Restart the server with a report in flight and verify an
  idempotent report retry.

## 5. Phase 1 acceptance

- [ ] 5.1 Follow the documented install and setup flow on one x86-64 Linux
  Node and two Arm64 macOS Nodes on one tailnet. Run the
  [Phase 1 acceptance checks](../../../docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance)
  against one SQLite server with at least one Member in an existing Herdr
  session on each Node. Capture the Run, seating, cross-Node Delivery, report,
  closure, and repository evidence as seen from two clients. In separate
  server and Worker restart trials, apply the
  [shared single-host acceptance](../../../docs/roadmap/v0-0-2.md#v002-live-session-checks) recovery criteria
  to in-flight Deliveries across Nodes.

## 6. Shared application and seating

- [x] 6.1 Create `packages/application` in v0.0.2 for the shared lifecycle operations used by server entry points serving CLI and picker clients.

The MCP lifecycle entry points are tracked in
[MCP tools task 2.1](../define-mcp-tools/tasks.md#2-serve-the-phase-1-tools).

- [x] 6.2 Implement atomic initial seating and apply-plan commands with authenticated Operator and Member identities, per-seat observation checks, explicit transfers and reseats, and scoped seating-plan revisions. Exercise the Member identity boundary with test inputs.
- [x] 6.2.1 Exercise seating with issued Member tokens, verified bindings, and repository authorization in a server integration test.
- [x] 6.3 Add codecs starting at schema version 1 per new Event kind. Record Run start and end provenance and the resolved communication tag. Record the tagged actor for each new seat, including initial seating, and replay historical seating without rewriting it. Implement automatic registry activation and admission checks while retaining existing v1 fixtures.
- [x] 6.4 Exercise replay, command retries, plan failures, swaps, and final seating invariants. Make start, apply-plan, and session observation available in the application independently of Delivery results and candidate Events.

Popup integration is tracked in
[Herdr picker tasks 1.2 and 1.3](../add-herdr-formation-picker/tasks.md#1-connect-the-picker-to-formation-runs).

## 7. Candidate and Run completion

- [x] 7.3 Add ledger commands to record tagged Run termination and to write Assignments and reports against an expected Member seat binding. Check the binding and open Assignments in the write transaction.
- [x] 7.3.1 Connect the Assignment, Report, and Run termination ledger commands to the shared authorization policy in the application layer.
- [x] 7.3.2 Fence old Deliveries with a one-time input admission and verify terminal and unresolved-input cases.

Integration admission is verified in [manual Integration task 2.5](../record-manual-integration/tasks.md#2-verify-and-record-manual-integration).

- [x] 7.3.2g Retain accepted hook Receipts through subscription disconnects and resume pending submissions with their original command IDs after reconnecting.
- [x] 7.3.2h Retain Receipts while the reader registry temporarily blocks their Event kind. Allow unrelated Receipts and heartbeats to proceed.
- [x] 7.3.2i Apply [Worker hook Receipt durability](design.md#v002-worker-hook-receipt-durability) on Linux and macOS. Replay after Server replacement and Worker process restart with the original IDs and evidence. Verify SQLite and PostgreSQL, deduplication, and corrupt-record handling. Leave outcomes unknown when evidence is unavailable.
- [x] 7.3.3 Store bounded report bodies separately from replay facts. Gate the versioned Event payload on reader capability, preserve metadata-only reports, and expose available content to authorized Assignment report readers. Stop serving report text after 30 days and purge it without changing replay or retry results.

## 8. Failure handling and verification

- [x] 8.1 Expose stable typed failures with actionable commands in CLI terminal and JSON output. Update the shared CLI failure classification.
- [x] 8.2 Verify configuration and adapter boundaries with provider-neutral session fixtures.
- [x] 8.2.1 Expose Operator input abandonment with a required reason, show the server deadline on an early rejection, and mark Receipts recorded after Run end in CLI status.
- [x] 8.4 Run the [SQLite replay fixture](../../../docs/experiments/formation/run-lifecycle-replay.md) for the ledger and application portion of single-host acceptance. Reopen the ledger after losing an Assignment reply and verify that command retries preserve the recorded result without appending another Event.
- [ ] 8.4.1 Use the [shared single-host acceptance](../../../docs/roadmap/v0-0-2.md#v002-live-session-checks)
  for interrupted Delivery, Receipt reconciliation, and deferral. The
  [isolated recovery retest](../../../docs/experiments/formation/single-host-acceptance.md#isolated-recovery-retest-at-11179531)
  records the four SQLite recovery cases. Verify Git Integration separately
  in manual Integration task 2.5.

The controlled measurements are specified in the
[Run lifecycle measurement plan](../measure-formation-workflow/tasks.md#5-measure-run-lifecycle).

This change introduces `formation-run-lifecycle`. Once its acceptance
criteria are satisfied, archive it before changes that add, modify, or
remove requirements for that capability. For example,
[`cancel-formation-assignments`](../cancel-formation-assignments/specs/formation-run-lifecycle/spec.md)
adds requirements and follows this change in the archive order.

During the `5b1e5050` audit, strict validation passed for the historical
`extend-run-lifecycle` delta while its base was absent from
`openspec/specs`. The tool reported the archive restriction without an
archive attempt.

## Deferred after v0.0.2
- [ ] 7.3.2b (Post-release compatibility) Preserve Worker heartbeats during Delivery deferral when the peer lacks input admission.
- [ ] 7.3.2c (Post-release observability) Let shared client callers recover the unresolved Delivery ID from a typed closure rejection.
- [ ] 7.3.2d (Post-release Worker shutdown) Finish reading already accepted local hook connections before disconnecting.
- [ ] 7.3.2e (Post-release concurrency) Isolate Worker heartbeat processing from other Nodes waiting for the Delivery writer.
- [ ] 7.3.2f (Post-release reader registry) Keep reader codec gating conservative when the database wall clock jumps forward.

Shipper declaration, start and replay, and host workflow validation are
tracked in
[repository shipping policy task 1.2](../configure-repository-shipping-policy/tasks.md#1-wire-formation-policy-inputs).
Candidate and Integration work is tracked in [manual Integration](../record-manual-integration/tasks.md).
