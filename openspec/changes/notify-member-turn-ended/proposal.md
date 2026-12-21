# Notify the coordinator when work may need attention

## Why

Unfinished work can become invisible when its window disappears, a Task
recovery check goes unanswered, or a Member finishes a turn without a
Report. A notice can itself go undelivered while the coordinator has no
seat or route.

## What Changes

- Stage 1 makes confirmed window loss and undelivered notices visible.
  It preserves the existing Herdr path and verifies window loss in
  ordinary terminals. The current coordinator and Team Operator can
  inspect outstanding notice outcomes through Team status.
- Stage 2 reports an unanswered Task recovery check that the Server
  actually published. It leaves normal capacity and placement waits
  on their existing recovery paths.
- Stage 3 reports verified turn completion without a new Report. Start
  with owned Codex and enable other configurations only with evidence of
  final turn completion and Report correlation.

## Capabilities

### New Capabilities

- `member-turn-end-notice`: Coordinator notices for confirmed window
  loss, unanswered Task recovery checks, and verified turn completion
  without a Report.

## Impact

Reuse the existing Message, Command ID and direct delivery contracts.
Stage 1 keeps supplemental evidence only across gaps in the existing
notice records. Stage 2 uses one deadline claim in the existing recovery
check lifecycle.
Stage 3 uses verified provider events. Implementation proceeds in stage
order after design review.
