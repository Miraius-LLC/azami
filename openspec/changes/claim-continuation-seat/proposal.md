# Proposal

## Why

A person can continue talking in a Claude background fork while the
original process still runs. Delivery needs to follow the conversation
the person is using, including when they return to an earlier branch.

## What Changes

- Follow the newest verified human submission in the seated conversation's
  lineage, using UserPromptSubmit with positive evidence of human ingress.
  Task and Message delivery and other agent turns do not move a seat.
- Keep the Member and Role on the same enrolled Node. Fence the old
  placement and reservations in the same write, then notify the coordinator.
- Qualify human-ingress evidence and background native delivery through
  the real Worker and both Ledger backends before enabling this path.

## Capabilities

### New Capabilities

- `continuation-seat-claim`: Follow the latest verified human turn across branches of the seated conversation.

### Modified Capabilities

None.

## Impact

Reuse the shared rebind writer, Worker observations and native admission.
Add a scoped authority for a verified human submission. Existing
coordinator and Operator paths retain their scope. Codex is outside this
change.
