# Proposal

## Why

Claude Code can start a fork in a pane while Herdr still reports the
previous conversation. Azami then observes a session that cannot receive
native Delivery or provide a current Member binding. Fix the observation
at its source so existing placement recovery can see the current
foreground session.

## What Changes

- Accept Claude Code SessionStart notifications from Azami's installed
  hook on the existing private Worker hook socket.
- Resolve Claude session identity from the verified foreground process
  and its current native registration. Use the same identity for Worker
  observation, native delivery and CLI Member binding checks.
- Keep SessionStart independent of seat recovery. The existing explicit
  placement change remains the authority for transferring access.

## Capabilities

### Modified Capabilities

- `member-identity` gains verified Claude foreground session observation,
  including precedence when the pane provider reports a different ID.

## Impact

The change affects Claude hook settings and local intake, the Worker
observation and native route, and the CLI's local Member lookup. Server
RPCs, ledger records and user-facing commands keep their existing shape.
