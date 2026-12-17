# Proposal

## Why

Historical Task entries can fill the first page of `azami task list`. A Delivery Receipt also cannot tell the coordinator whether a Result is ready for review.

## What Changes

- Show open Tasks by default in both terminal and JSON output.
- Show the assignee's Member ID and the current Task status, including a submitted Result.
- Use `--all` to include historical work and cancellation notices.

## Capabilities

### New Capabilities

- `task-list` — A paged view of current work and its recorded history.

### Modified Capabilities

None.

## Impact

Affects the Task list CLI, existing read requests, and guidance for reading cancellation notices. Ledger Events and stored data stay unchanged.
