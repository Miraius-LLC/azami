# Proposal

## Why

A terminal host can recreate its windows while the same conversations
resume. The Ledger still has the Members, Roles and Messages, but the old
window addresses can prevent those Members from reading or receiving work.
A coordinator can lose their own seat this way.

## What Changes

- Recover the existing seat, including a coordinator seat, on the same
  enrolled Node and OS user when an observation update verifies the
  same conversation in one foreground launch. Reuse the Worker-authorized
  reconnect intent and shared rebind write.
- Let the verified caller use `azami member reconnect` once if automatic
  recovery has not run. After a provider restart, an explicitly verified
  caller in the same pane can recover even if its conversation UUID has
  changed. A registered Node can also start a separate Team from that
  pane while preserving the existing placement.
- When a normal Member operation finds a recoverable seat, explain the
  stale placement and show the existing reconnect command.
- Retain the Team, Member, Role and work. Wake eligible waiting Messages
  through the existing delivery path on commit.

## Capabilities

### Modified Capabilities

- `coordinator-seat-recovery`: Self-reconnect can recover a stale window
  address across provider replacement when the same Node's Worker
  verifies the foreground and conversation continuity, even without a
  command from that window.

## Impact

Start from the integration line with a window-bearing rebind Event,
its delivery-seat projection and direct Delivery claims. Reuse the current command, local Worker
connection, rebind transition, Command ID and delivery recovery. No
Operator credential is needed. Existing authorized manual
recovery remains available. The initial acceptance case is Claude Code
on macOS and Linux. The contract uses opaque targets and leaves provider
specific evidence at the Worker boundary.
