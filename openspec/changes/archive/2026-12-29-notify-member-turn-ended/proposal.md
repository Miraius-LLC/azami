# Notify the coordinator when work may need attention

## Why

Unfinished work can become invisible when its window disappears or a
Member finishes a turn without a Report. A notice can itself go
undelivered while the coordinator has no seat or route.

## What Changes

- Stage 1 makes confirmed window loss and undelivered notices visible.
  It preserves the existing Herdr path and verifies window loss in
  ordinary terminals. The current coordinator and Team Operator can
  inspect outstanding notice outcomes through Team status.
- Stage 2 verifies that an unanswered read-only Task recovery check
  releases its slot and leaves normal recovery available.
- Verified turn completion without a new Report remains in
  [next-release verification](../../../../docs/roadmap/v0-0-3.md#next-release-verification).

## Capabilities

### New Capabilities

- `member-turn-end-notice`: Confirmed window-loss notices and recovery after unanswered checks.

## Impact

Reuse the existing Message, Command ID and direct delivery contracts.
Stage 1 keeps supplemental evidence only across gaps in the existing
notice records. Stage 2 uses one deadline claim in the existing recovery
check lifecycle.
