# Proposal

## Why

Claude Code can continue an occupied conversation in a background fork
while the original process still runs. The new process can receive
native input, but copied history alone cannot designate the seat's next
recipient.

## What Changes

- Verify a claim from the successor Claude session against a managed,
  one-use nomination of that successor from the old placement's provider.
- Transfer the same Member and Role on the same enrolled Node and fence
  the old placement in one write. Use the verified background endpoint
  for native input and keep older input evidence with the original attempt.
- Qualify one managed Claude path through the real Worker and both
  Ledger backends. A plain fork, resume or SessionStart event by itself
  leaves the placement as it was.

## Capabilities

### New Capabilities

- `continuation-seat-claim`: Transfer an occupied seat to one designated and verified Claude continuation.

### Modified Capabilities

None.

## Impact

Reuse the shared rebind writer, Worker observation and native input
checks. Add one scoped authority for a nominated successor. Existing
coordinator and Operator paths retain their current scope. Codex is
outside this change.
