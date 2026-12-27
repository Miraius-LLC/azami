## Why

A deferred Task can wait through its retry interval after the Worker
has verified the original window and conversation again.

## What Changes

- Recheck a deferred Task when the same destination has a new verified
  observation after an observation failure.
- Keep the existing Delivery admission, ordering, and Receipt rules.

## Capabilities

### Modified Capabilities

- `task-create-delivery`: Advance the read-only recovery check on a
  verified return of the original destination.

## Impact

The change affects the Server's deferred Task scan and uses the existing
Worker observation signal. Message and Report dispatch already reacts to
changed window observations.
