# Tasks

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
