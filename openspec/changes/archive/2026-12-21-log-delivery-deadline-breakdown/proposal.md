# Proposal

## Why

Slow admission, stale observation, and slow App Server initialization can
leave the same pre-input timeout in the Ledger. Operators need to locate
the wait without collecting agent input.

## What Changes

- Add one structured Worker diagnostic when native Delivery hits a known
  deadline before input.
- Use the existing delivery budgets and diagnostic sink.

## Capabilities

### Modified Capabilities

- `message-delivery`: Identify waits leading to a known pre-input deadline.

## Impact

Worker diagnostics and operational documentation. Delivery behavior,
recovery, the RPC contract, and the Ledger remain unchanged.
