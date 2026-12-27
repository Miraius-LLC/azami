## Why

Concurrent reads from a seated window can fail when the managed Worker drops an observation request without replying.

## What Changes

- Wait for available capacity within the existing observation deadline.
- Distinguish an expired lookup from an observed window with no matching target.
- Keep seat continuation and reconnect independent of the lookup wait.
