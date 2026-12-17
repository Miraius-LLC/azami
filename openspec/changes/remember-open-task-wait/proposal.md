## Why

A coordinator can already wait for every open Task in one Team. Repeated waits
still require copying a continuation cursor or maintaining a local wrapper.

## What Changes

- Teach existing Task and seat defaults in help and bundled skills.
- Remember the last successfully printed Report for the all-open wait on
  this machine, subject to verification of the Ledger history and seat.
- Keep explicit Task lists and explicit cursors independent of saved state.
- Default Task reads to the latest Report and Message reads to the newest unread
  received Message. Preserve explicit history, paging and exact Message reads.

## Capabilities

### New Capabilities

- `remembered-open-task-wait`: Safely resume the coordinator's all-open wait
  across CLI invocations.

### Modified Capabilities

None.

## Impact

CLI, localized help and guidance, the existing prepared wait protocol,
and the server's authorized open-Task read. No Ledger migration is needed.
