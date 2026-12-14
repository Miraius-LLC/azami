## Why

An ordinary Delivery reservation can outlive its closed Task and permanently block managed Worker replacement. The retirement barrier needs to distinguish obsolete reservations from active work.

## What Changes

- Ignore reservations for ordinary Deliveries of closed Tasks once no input is unresolved.
- Continue auditing active Deliveries, including cancellation notices, under the existing generation fence.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `run-ledger` — classify closed-Task Delivery reservations when auditing Worker retirement.

## Impact

Formation replay and the existing Worker retirement audit. The ledger format, transport and CLI surface are unchanged.
