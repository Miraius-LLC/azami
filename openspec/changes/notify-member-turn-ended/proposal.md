# Notify the coordinator when work may need attention

## Why

A coordinator can wait indefinitely when the window of a Member with open
Tasks disappears. Start with that observable loss. A turn ending without a
Report is a separate follow-up.

## What Changes

- First, send one direct Message after current observations confirm that
  a seated window with unfinished work disappeared. Name the Member and
  Tasks and show how to start recovery. Use the Team's language.
- Later, consider a direct Message for the first qualifying verified turn
  end since the latest Report on the same Team and Task.
- Keep the Task and its seat as they were. Use the existing Message
  record, Command ID, and direct delivery route across terminal providers.

## Capabilities

### New Capabilities

- `member-turn-end-notice`: Coordinator notices for confirmed window loss,
  with a separate follow-up for unreported turn completion.

## Impact

The first stage uses the existing observation and direct Message paths.
The turn-end follow-up may change hook installation and intake. The first
stage needs no new hook, periodic observation pass, per-turn request, or
Ledger migration.
