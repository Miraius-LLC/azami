# Proposal

## Why

An unexpected delivery-child exit leaves the managed Worker host alive but
unable to deliver until an operator restarts it.

## What Changes

- Allow one automatic delivery-child recovery per live host, after verified
  process exit and only for the same validated executable and registration.
- Keep retained Receipts and the existing protections against repeating input.
  Show the reason and restart guidance when delivery remains stopped.

## Capabilities

### Modified Capabilities

- `installation-convergence`: Recover an unexpectedly exited managed delivery
  child once without changing installation or operator stop behavior.

## Impact

Managed Worker supervision, existing node diagnostics, and service documentation
change. This adds no command, setting, or protocol.
