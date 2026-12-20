## Why

A coordinator can be blocked by an unresolved Delivery even when the Team's
Operator credential is unavailable from the coordinator's seat.

## What Changes

- Allow the current coordinator to abandon unresolved Delivery input in their
  own Team from a verified seat.
- Accept a full Delivery ID or an eight-character Delivery reference.
- Point unresolved input guidance to the coordinator's recovery command.

## Capabilities

### Modified Capabilities

- `formation-run-lifecycle`: Authorize Team-scoped recovery of unknown input.

## Impact

Updates the CLI, Formation command authorization, and Ledger command checks.
The command uses the existing RPC and persisted event format. The Delivery
notice adds a reason code for coordinator abandonment.
