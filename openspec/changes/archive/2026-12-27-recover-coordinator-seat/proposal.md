# Proposal

## Why

When a Team's coordinator loses their session, Member rebind cannot
help because that operation needs a current coordinator. The Team can
still have pending work and private Messages. Recover the same
coordinator identity without recreating the Team or its Tasks.

## What Changes

- Let the owning Operator use the existing picker and `member rebind`
  to confirm a replacement session in the coordinator's same observed
  target on the same enrolled Node. Retain the Member and Role.
- Verify current Worker evidence and retire the old placement in the
  shared rebind write. An enrolled Worker supplies observations and
  cannot on its own assume an existing coordinator's authority.
- Resume eligible pending, body-free Message notices through the
  existing delivery path. In the rebind write, check the old placement,
  fence the old Delivery and advance the existing notice reference.
  Preserve original Message IDs, deadlines and queue slots. Keep earlier
  or uncertain input attached to its original attempt.
- Define the contract in Worker targets and bindings so Claude Code
  and Codex can use a supported provider independently of Herdr.
  Verify recovery after a real Claude Code Remote Control switch
  before shipping.

An enrolled Worker can also start a separate Team from its verified
source pane after the old window disappears. Creating that Team preserves
the original seat. A reused pane number establishes no continuity for
self-reconnect. The existing authorized rebind workflow remains available.

## Capabilities

### New Capabilities

- `coordinator-seat-recovery`: Explicit recovery of a stale coordinator placement and resumption of eligible pending Message notices.

### Modified Capabilities

None.

## Impact

This change builds on the shared placement transition and observation
guard in `rebind-member-session`. It changes authorization for a
coordinator target and how an eligible Message notice is scheduled after
rebind. It uses the existing Operator credential, Member authority,
and native notice transport. It does not start or stop agent processes.
