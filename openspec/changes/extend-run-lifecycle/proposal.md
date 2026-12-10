## Why

Runs need a durable way to release Roles, move work to another agent
session, and finish after their Assignments and in-flight Delivery inputs
are settled.
These operations protect work and authority when a session changes and
make the final state recoverable after restart.

## What Changes

- Start a Run with its initial seating in one command. Apply a confirmed
  plan of additions, removals, transfers, and explicit reseats as one atomic command.

- Vacate a Role after its Member's open Assignments have been resolved.
- Replace a Member with a different agent session in the same Role and
  record explicit handovers for the outgoing Member's open Assignments.
- Close result-only Assignments through coordinator acceptance. The
  [manual Integration change](../record-manual-integration/proposal.md)
  owns Candidate evaluation and verified closure for code work.
- Demonstrate one delivery across a server restart on one host in v0.0.2.
  Keep the formal three-Node acceptance Run for a later release.
- End a Run once its open Assignments and unresolved Delivery inputs
  are settled. Keep its history available for authorized reads.
- Define immutable Events, replay, command retries, and CLI failure
  outcomes for these operations.

## Capabilities

### New Capabilities

### Modified Capabilities

- `formation-definition`: Accept an optional root Shipper Role after
  v0.0.2. Task 1.5 tracks the declaration and its start/replay contract.

- `formation-run-lifecycle`: Add explicit commands for leaving a Role,
  transferring a Role and its open work, and ending a Run.

## Impact

The Formation domain, server command handlers, Ledger codec and
compatibility metadata, and CLI failure reporting will support these
transitions. The v0.0.2 change provides the server contract for clients
that manage seating.
