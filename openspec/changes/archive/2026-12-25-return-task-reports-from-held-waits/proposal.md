# Proposal

## Why

Once idle backoff reaches five seconds, a committed Report usually waits
until the next CLI poll. In the controlled arrival phase the median was
4.98 seconds, and a separate invocation was needed for the body.
The existing prepared reader already pins the caller and tracks each
Task's read position. Use it to wait for a commit and retrieve the
matching body in the same invocation.

## What Changes

- Hold eligible reads on the existing Task wait RPC for at most five
  seconds for up to 16 Tasks. A Server-local signal after a Report commit prompts a fresh
  authorized read. The next immediate request covers a missed signal. Larger waits use short reads.
- Release held reads at Server quiescing and resume within the original
  invocation deadline and placement.
- Return the matching Report's retained text in terminal and JSON
  output. Include an exact read command if the text exceeds the output
  limit. Preserve the Report match, cursor and authentication rules.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `task-wait-batch-reads`: bound an idle held read and resume ordered visits.
- `formation-cli`: return the matching Report body and preserve wait semantics.

## Impact

The CLI executable, prepared reader, shared Report submit handler and
Server phase gate own the change. It uses matched peers, the current
Ledger schema and one Server. No release setting, command, or migration
is needed. The spec deltas build on
[batched Task wait](../2026-12-25-batch-task-wait-reads/) and
[Task report waiting](../2026-12-21-wait-for-task-reports/).
