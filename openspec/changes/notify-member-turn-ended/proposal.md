# Notify the coordinator when work may need attention

## Why

A coordinator can wait indefinitely when a Member ends a turn with an open
Task and no new Report, or when an undelivered Task stops progressing past
its scheduled recovery check. Both conditions need a timely signal to the
coordinator.

## What Changes

- Stage 1 sends a direct Message for the first qualifying verified turn
  end since the latest Report on the same Team and Task. It also sends one
  notice when a Task makes no progress by the scheduled recovery check's
  response deadline.
- Stage 2 includes confirmed loss of a seated window with unfinished work.
  The notice uses the Team's language, names the Member and Tasks, and
  shows how to start recovery. The implementation and its verification
  already exist.
- A separate follow-up preserves Reports and Messages waiting for a
  verified coordinator seat and exposes the wait to the author.
- Use the existing Message record, Command ID, and direct delivery route
  across terminal providers. Notices leave Task and seat decisions with
  the coordinator.

## Capabilities

### New Capabilities

- `member-turn-end-notice`: Coordinator notices for verified turn ends
  without a Report, missed Task recovery checks, and confirmed window loss.

## Impact

Stage 1 extends hook installation and intake for verified turn evidence and
uses the existing recovery schedule for stalled deliveries. Both notices
use the existing direct Message path. Stage 2 uses the existing complete
observation baseline. Neither stage adds periodic window observation or
requires a Ledger migration.
