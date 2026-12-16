# Proposal

## Why

Claude Code can start a fork in a pane while Herdr still reports the
previous conversation. Azami then observes a session that cannot receive
native Delivery or provide a current Member binding. Fix the observation
at its source so existing placement recovery can see the current
foreground session.

## What Changes

- Resolve Claude session identity from the verified foreground process
  and its current native registration. Reconcile panes with missing
  provider IDs through the existing observation cycle.
- Keep ordinary reads and writes available for a matching occupied
  seat during a socket-only interruption. Require complete evidence
  for selecting a replacement or sending native input.
- Keep foreground observation independent of seat recovery. The existing explicit
  placement change remains the authority for transferring access.

## Capabilities

### Modified Capabilities

- `member-identity` gains verified Claude foreground session observation,
  including precedence when the pane provider reports a different ID.

## Impact

The change affects local Receipt intake, Worker observation and native
routing, and the CLI's local Member lookup. The
existing observation report may carry a continuity-only indicator.
Server RPCs, ledger records and user-facing commands stay the same.
