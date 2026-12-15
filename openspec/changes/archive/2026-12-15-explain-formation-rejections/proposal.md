## Why

Formation callers need to distinguish bad page cursors from bad filters and know when a Report was rejected before it was recorded.

## What Changes

- Identify an invalid Team directory page token and show how to restart with the original filters.
- Preserve known ledger write rejections and explain how to repair a Report that exceeds the size limit.
- Explain when adding a Role requires a newer server.

- Distinguish Team read failures, target seat refusals, and refusals during Worker retirement.

## Capabilities

### Modified Capabilities

- `cli-failures`: Explain known Formation request rejections.

## Impact

The server and client use existing RPC error fields. Team directory rows and the wire schema stay the same.
