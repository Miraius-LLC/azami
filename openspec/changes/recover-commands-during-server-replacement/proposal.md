# Proposal

## Why

The [development replacement trial](../../../docs/experiments/server/develop-server-swap.md#results)
lost three command attempts during an otherwise successful single-Server handoff.
The same-build control also exposed a Member credential rejection. A candidate
activated unused Event versions at startup and the previous reader refused to
reopen the Ledger. Routine approved development replacements should preserve
active work without visible command failures, duplicate or missing work, or
manual recovery.

## What Changes

- Stage 1 restores existing command paths within their deadlines. Resume
  reads at their original position, reconcile uncertain create/write
  results by Command ID, and preserve authority and placement. Verify
  recovery and Worker Receipt convergence locally and over remote TLS.
- Stage 2 activates a gated Event version atomically with its first
  persisted Event under the writer fence. Require confirmed drain,
  retirement and exit of the previous Server for the normal replacement
  path. Stage 1 can be implemented and verified independently.

## Capabilities

### New Capabilities

- `development-server-replacement`: Bounded command recovery and acceptance for a single serving Server and an approved reused development Ledger.

### Modified Capabilities

- `run-ledger`: Tie gated codec activation to the first committed Event.

## Impact

CLI command entry, shared client, Server admission and member preparation,
ledger reader registration, and SQLite/PostgreSQL append paths. Coordinate
with [server-client](../archive/2026-12-29-add-server-client/specs/server-client/spec.md) and
[share-formation-command-entry](../archive/2026-12-28-share-formation-command-entry/proposal.md).
The change keeps the existing CLI commands, Ledger payloads, Worker fences,
and public v0.0.3 [fresh Ledger policy](../../../docs/adr/0013-fresh-ledger-release-cutover.md).
