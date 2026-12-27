# Proposal

## Why

Coordinators currently create liaison Teams and Tasks to exchange updates across
projects. Questions and replies also need a communication path that preserves
the original Task's scope and works when a native notice cannot be delivered.

## What Changes

- Add `message write` for one authorized recipient and `message read` for the
  current Member's inbox. Support direct correspondence between seated
  Members of the same active Team, and
  coordinator contact across Teams under one Operator on one Server.
- Use the shared Formation entry for Message sends, reads and explicit
  Command ID lookups. An uninterrupted call uses one connection and two RPCs.
- Record Messages before dispatch and recover unreserved notices on restart
  or Worker reconnection. Deliver the body through a verified native
  route, with a read command when the body is unavailable. Keep the inbox
  readable independently of the notice outcome.
- Define address resolution, write reconciliation by Command ID with the
  current notice state, private body retention and storage budgets, and
  sender, recipient, and notification limits. Treat delivery evidence and
  human or agent attention as separate facts.

## Capabilities

### New Capabilities

- `team-messages` covers addressed correspondence, private inbox reads, and
  optional native notices for recorded Messages.

### Modified Capabilities

Existing Task and cancellation Delivery contracts remain in force.

## Impact

The change adds a typed application path, ledger facts and projections in the
storage adapter, a notice purpose in the protocol and Worker, and two CLI
verbs with localized help and guidance. The Team resolver is shared with the
Stage 2 Team naming design. This targets the fresh v0.0.3 ledger with matching
CLI, Server, and Worker builds.

[Research](../../../../docs/research/cross-team-message.md) ·
[Need review A](../../../../docs/reviews/2026-12-15-cross-team-message-workflow-review.md) ·
[Need review B](../../../../docs/reviews/2026-12-15-cross-team-message-delivery-review.md)
