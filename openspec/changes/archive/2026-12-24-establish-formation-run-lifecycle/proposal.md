# Proposal

## Why

A coordinator needs to start a Run, send bounded work to a Member on
another Node, and close the Assignment with its evidence intact. This
proposal specifies the durable lifecycle and how to verify it in Phase 1.

## What Changes

- Validate a TOML Formation, start a Run, and seat its coordinator and Members
  in existing Claude Code and Codex sessions in Herdr.
- Create and deliver scoped Assignments through the central server. Keep
  server dispatch, pane handoff, agent acceptance, and Assignment
  acknowledgment independently observable.
- Accept Member reports, make them visible to the coordinator, and record
  the coordinator's decision to close an Assignment.
- Provide a common Run history to independently connected clients. Preserve
  Assignment, Delivery, and report identities and evidence across separate
  server and Worker restarts.
- Verify the slice with one SQLite-backed deployment and a Member on each
  of three Nodes on the same Tailscale tailnet for
  [Phase 1 acceptance](../../../../docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance).
- Start a Run with its initial seating in one atomic command. Apply confirmed
  seating plans with additions, removals, explicit transfers, and reseats.
- Vacate a Role once the Member's open work is resolved, or hand over open
  Assignments explicitly when transferring the Role to another session.
- Close result-only Assignments through coordinator acceptance. End a Run
  once its Assignments and unresolved Delivery inputs are settled, and keep
  its history available to authorized readers.
- Define immutable Events, replay, command retries, and stable CLI failures
  for these lifecycle operations.
- Exercise a server restart on one host for v0.0.2. Keep the formal
  three-Node Phase 1 acceptance Run as a separate, later requirement.

## Capabilities

### New Capabilities

- `formation-run-lifecycle`: Run start, seating, bounded Assignment creation,
  Delivery and acknowledgment, Member reporting, coordinator closure, and
  ledger-backed observation and recovery.

### Modified Capabilities

None. This proposal includes the requirements previously developed in
`extend-run-lifecycle` under the new `formation-run-lifecycle` capability.

## Impact

The Formation domain, application use cases, storage adapter, protocol and
client packages, server, CLI, Worker, and bundled Herdr plugin gain work in
the implementation phase. [ADR 0002](../../../../docs/adr/0002-layout-and-boundaries.md)
defines their dependency boundaries. [ADR 0014](../../../../docs/adr/0014-keep-checks-and-shipping-outside-core.md)
leaves Git integration to repository tools. Pane spawning and recycling
are outside this change.

## Closure

The v0.0.3 Ledger baseline and current Run Ledger and Task specifications define the shipped lifecycle. The older Assignment projection, staged migration, and reader rollout plan are superseded. Retained history, cross-backend replay, and authorized reads remain covered by Ledger contract checks and independent replacement and pagination tests.
