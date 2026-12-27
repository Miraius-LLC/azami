# Tasks

## 1. Align the foundation contracts

- [x] 1.1 Resolve enrollment and repository authorization. Implement short-lived Member credential issuance with a verified local binding and test expiry, session replacement and recovery without command replay. Use actor and Event contracts from `establish-formation-run-lifecycle`.
  Wire enrollment and Member credential exchange to the live Worker connection in 2.1.
- [x] 1.2 Use the public contract from `extend-plugin-host-services`. Exercise observation snapshots and continuity, conditional send outcomes, and resolved non-secret settings at the Worker boundary.
- [x] 1.3 Use the registered Worker liveness and reconnect keys from `add-shared-config`. Reuse shared client and delivery settings.
  Use the registered repository-read limit when implementing 2.4 in v0.0.3.
- [x] 1.4 Align the picker and Run lifecycle deltas with server-projected observations and per-binding seating preconditions. Use the operator term from the ADR 0008 change.

## 2. Connect and project

- [x] 2.1 Complete the live Worker connection and Member credential exchange.
- [x] 2.1.1 Add the enrollment, Worker handshake, generation-aware subscription, heartbeat and receipt wire contract. Verify legacy decoding and stable identities across reconnect on the wire.
- [x] 2.1.2 Wire Operator-managed enrollment and revocation, durable registration, the Worker handshake and resource report, outbound deliveries, generation fencing, heartbeats, and bounded reconnect.
- [x] 2.1.3 Exchange Member credentials after local binding re-verification and authenticate Members in server handlers. The live Worker observation handler is part of 2.2.6.
- [x] 2.2 Implement structured observation snapshots and ordered updates through the Worker provider, and serve the revisioned projection to clients.
- [x] 2.2.1 Consume the provider snapshot and ordered pane changes in the Worker. Invalidate the current view after continuity loss and require a fresh snapshot.
- [x] 2.2.2 Define the Worker observation report wire contract for generation-scoped snapshots, ordered pane updates and removals, continuity loss, and resynchronization.
- [x] 2.2.3 Implement the server-side observation projection with Node and generation fencing, sequence recovery, freshness, and per-binding revisions.
- [x] 2.2.4 Define the picker read wire contract and shared client call for revisioned pane observations and optional Run seating.
- [x] 2.2.5 Prepare generation-scoped observation reports from the Worker host, with an initial snapshot, ordered pane updates, and a fresh snapshot after lost continuity.
- [x] 2.2.6 Send those reports through the generation-aware Worker connection from 2.1 and apply the existing server projection and resynchronization contract. Verify that the Worker reports reach the existing server projection through that connection.
- [x] 2.3 Check snapshot continuity, wrong Node attribution, duplicate updates, stale seating, and replacement after observation.
  Verify that projected binding evidence remains valid only for the
  current Node, pane, and session.
- [x] 2.3.1 Expose a pending session and its recovery action in the picker and seating rejections. Verify that a pane becomes eligible when its host reports the native session ID.
- [ ] 2.4 Implement authorized immutable repository reads, correlated evidence and content provenance. Cover traversal, oversized responses, missing history, digest mismatch and conflicting retries.

## 3. Verify recovery and latency

- [x] 3.1 Exercise disconnect, server restart, Worker restart and compatible replacement in deterministic tests. Assert durable identity and deduplicated receipt handling.
  - [x] 3.1.1 Exercise connection recovery with the existing runtime
    fixture. Verify stable Node identity and fresh connection generations
    after disconnection, server restart, Worker restart, and replacement.
  - [x] 3.1.2 After the server records durable Delivery Receipts, retry the
    same receipt across a generation change and verify one recorded Event.
  - [x] 3.1.3 Verify Worker connection loss, sampled reconnect attempts, and
    recovery timing in the replacement fixture. Document where operators
    can read Worker diagnostics.

- [ ] 3.2 Use the [shared single-host acceptance](../../../../docs/roadmap/v0-0-2.md#v002-live-session-checks) for live evidence.
  In Worker connection fixtures, reject a stale target after reconnect and
  ensure an old generation cannot replace the current binding.
- [x] 3.4 Run workspace checks and strict OpenSpec validation.
  These checks cover the current implementation. The
  [single-host acceptance record](../../../../docs/experiments/formation/single-host-acceptance.md#acceptance-status)
  supplies live Worker and Receipt evidence. Task 3.2 also requires the
  reconnect and stale-binding cases listed above.

Controlled measurements from task 3.3 moved to
[Worker connection measurements](../2026-12-28-measure-formation-workflow/tasks.md#3-measure-worker-connections-and-projections).

## Herdr activity reconciliation

- [x] Keep one lifecycle subscription across pane addition and removal.
  Exercise the snapshot attempt cap during continuous invalidation.
- [x] Reconcile quiet observations every five seconds. Exercise unchanged
  snapshots and activity-only changes without events or timing sleeps.
- [x] Recover from a removed and recreated Herdr socket and discard a
  snapshot invalidated during reconnection. Record the cadence decision in
  the [30-pane experiment](../../../../docs/experiments/herdr/observation-snapshot-cadence.md).
