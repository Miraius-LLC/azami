## Why

A Task can commit before the Server finishes dispatching its Delivery.
The current reply can make this look like a failed creation and prompt
a second Task under a new Command ID.

## What Changes

- Return the recorded Task ID with a separate Delivery observation.
- Explain queueing, recorded deferral, or lack of confirmation and point
  to Team status. Preserve the existing commit and replay semantics.

## Capabilities

### New Capabilities

- `task-create-delivery`: Report the recorded Task and the Delivery observation separately.

### Modified Capabilities

None.

## Impact

Additive CreateAssignment response fields and CLI success output. No new
Ledger data, wire request fields, or Delivery transitions.
