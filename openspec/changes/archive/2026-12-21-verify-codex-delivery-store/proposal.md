## Why

The Worker can find a Codex executable and a valid Herdr session while the executable uses a different thread store. In that case the pane can remain idle and the delivery can appear uncertain.

## What Changes

- Check the exact Codex thread through the resolved Codex endpoint before reserving input.
- Report a missing thread as a native route deferral and show the reason with the affected Member's seat.
- Record a fixed diagnostic category for queue RPC failures while keeping delivery text and raw responses private.

## Capabilities

### Modified Capabilities

- `message-delivery` adds a Codex route check and delivery diagnostics.
