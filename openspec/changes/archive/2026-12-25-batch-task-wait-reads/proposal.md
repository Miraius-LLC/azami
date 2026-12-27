# Proposal

## Why

Long waits use one report read per Task page. The CLI already advances
past consumed pages within one invocation, but the server reloads Team
history on each page and fetches bodies that wait does not display.

## What Changes

- Add bounded same-Team batches to the prepared report reader, with one
  current authorization snapshot for each batch.
- Keep the existing per-Task consumed positions, Result and Progress
  semantics, idle backoff and interruptible deadline. Return ordered
  report metadata without fetching retained text.
- Verify page advancement and PostgreSQL statement counts independently
  of any latency claim.

## Capabilities

### New Capabilities

- `task-wait-batch-reads`: bounded, authorized and resumable report
  observation through the shared Team command entry.

### Modified Capabilities

None. The single-Task report reader used by `task read` retains its
body and pagination behavior.

## Impact

Uses [shared command entry](../2026-12-28-share-formation-command-entry/design.md)
and preserves the [Task wait guide](../../../../docs/task-wait.md).
Changes the wait client, server and storage read boundary. The release
uses matched peers and the existing ledger. No migration is required.
