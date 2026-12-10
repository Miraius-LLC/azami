# Proposal

## Why

The workspace has a Formation domain scaffold and storage adapters. Phase 1
needs a working path for a coordinator to start a Run, send bounded work to a
Member on another Node, and close the Assignment with its evidence intact.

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
  of three Nodes on the same Tailscale tailnet, following [Phase 1 acceptance](../../../docs/adr/0007-phase-1-scope-and-central-server.md#phase-1-acceptance).

## Capabilities

### New Capabilities

- `formation-run-lifecycle`: Run start, seating, bounded Assignment creation,
  Delivery and acknowledgment, Member reporting, coordinator closure, and
  ledger-backed observation and recovery.

### Modified Capabilities

## Impact

The Formation domain, application use cases, storage adapter, protocol and
client packages, server, CLI, Worker, and bundled Herdr plugin gain work in
the implementation phase. [ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md)
defines their dependency boundaries. [Manual Integration](../record-manual-integration/proposal.md)
owns Candidate and review evidence and the verified Git workflow. Pane
spawning and recycling are outside this change.
