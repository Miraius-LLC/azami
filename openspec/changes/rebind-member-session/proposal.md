# Proposal

## Why

Clear, agent relaunch, or machine reboot can invalidate a seat even when
the person is still using the same window. Canceling Tasks and creating
another Member discards continuity the coordinator needs.

## What Changes

- Add explicit `azami member rebind MEMBER TARGET [--team TEAM]` for
  the current coordinator. The picker confirms the exact existing
  placement and the replacement binding on the same enrolled Node. The
  preview returns an eight-digit confirmation reference valid for five minutes.
- Preserve the Member ID, Role, Task IDs and history. A replacement
  Delivery stays in the original lineage and requires definitive
  non-submission recorded for the head's exact admission. Retire old
  offers without discarding their evidence. Show how to continue a Task
  whose input was not resent.
- Reuse an existing verified Worker route for Claude Code or Codex. This
  proposal covers seating after an agent has already started.
- Let an ordinary-terminal Claude Code conversation keep its seat when it
  reopens in a different window and the same Worker verifies the old process
  ended.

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
