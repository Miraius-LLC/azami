## Why

The current and preceding deployed CLI revisions use the shared Formation entry for seated pane listing, Task completion, and Team mutation. ADR 0003 now permits retiring their former Member RPC paths.

## What Changes

- Retire the standalone `ListMemberPanes` and `CloseAssignment` RPCs and return Connect `unimplemented` to authenticated callers when the Server is ready.
- Require Operator authority on standalone `CancelAssignment`, `RenameTeam`, and `EndRun`.
- Preserve shared entry and its existing wire numbers for all five Member operations.

## Impact

The Formation service, shared client, and compatibility tests change. The ledger format and CLI command surface remain stable.
