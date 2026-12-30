## Why

An owned Member conversation can lose a Task list response when a page of long summaries exceeds the local reply limit.

## What Changes

- Return the largest ordered prefix that fits in the local Task list reply.
- Use the Server's cursor for the final returned Task so the next request resumes there.
- Return the existing unavailable result when the first Task cannot fit.

## Capabilities

### Modified Capabilities

- `task-list`: Bound owned conversation replies by their serialized size and preserve continuation.

## Impact

The Windows owned Codex Task list relay uses the existing Server entries and scoped cursors.
