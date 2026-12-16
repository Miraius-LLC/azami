# Proposal

## Why

Clear, agent relaunch, or machine reboot can invalidate a seat even when
the person is still using the same window. Canceling Tasks and creating
another Member discards continuity the coordinator needs.

## What Changes

- Add explicit `azami member rebind MEMBER TARGET` for the current
  coordinator to bind the same Member to a verified replacement session
  on the same enrolled Node.
- Preserve the Member ID, Role, Task IDs and history. Only provably
  unsubmitted Task input can receive a new Delivery. Keep uncertain or
  accepted input on its original Delivery and show the continuation path.
- Reuse an existing verified Worker route for Claude Code or Codex. This
  proposal covers seating after an agent has already started.

## Capabilities

### New Capabilities

- `member-session-recovery`: Coordinator-authorized same-Member recovery and disposition of prior Delivery.

### Modified Capabilities

None.

## Impact

Adds a versioned placement transition under the existing seating writer
and extends target selection, Task continuation output, and Delivery
registration. The workflow requires a current authenticated coordinator.
Recovering an entirely unseated Team is a separate Operator decision.
