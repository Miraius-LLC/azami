# Deliver directly

## Why

Azami exists so that coordinators and Members can talk without effort. Today
a Message crosses a send-rate limit, a pending-notice cap, a five-minute
expiry, a periodic scan, three Ledger writes, and repeated session checks
before it reaches a window. Any delay along the way leaves it undelivered,
and the sender is not told. Agents that already share a native route reach
each other more reliably without Azami.

## What changes

- Record a Message, Task, cancellation, or Report once, then submit its whole
  body to the recipient's window at once.
- Use the agent's native route first. When it is unavailable or refuses the
  input, let the terminal plugin write into the window.
- Keep an undelivered item waiting without an expiry of its own, and tell the
  sender once.
- Match the recorded placement before sending Reports, notices, or native
  Claude input. A verified new placement can authorize the new conversation.
- Deliver Reports to the coordinator's conversation the same way.
- Remove the send-rate limit, pending-notice caps, notice expiry, Delivery
  scans, and the separate bind and input-admission writes.

## Capabilities

### New Capabilities

- `direct-delivery`: one record, one immediate submission, one outcome.

## Impact

Affects the protocol, Server, Worker, storage, and the Herdr plugin.
Supersedes the notice rules in
[add-team-messages](../2026-12-27-add-team-messages/proposal.md) and the precondition in
[deliver-guarded-herdr-text](../2026-12-27-deliver-guarded-herdr-text/proposal.md).
