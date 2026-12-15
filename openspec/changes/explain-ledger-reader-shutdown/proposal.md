# Proposal

## Why

A slow database operation can exhaust the Ledger reader renewal budget and stop the server. The current fatal diagnostic, readiness probe, and Worker service status leave operators and agents to piece together the cause and determine which parts have recovered.

## What Changes

- Retry known acquisition failures within the confirmed lease. For a fatal renewal failure, log the stage and next action, surface a stable failure code, and preserve a nonzero process exit.
- Explain current readiness through the existing `azami server check-ready` command and distinguish local Worker service status from a confirmed Worker connection.
- Keep the compatibility fence, existing restart policies, and commands. Revisit unattended recovery after incident frequency and impact are known.

## Capabilities

### New Capabilities

- `ledger-reader-diagnostics` — Observable renewal failures and recovery evidence across existing server and Worker surfaces.

### Modified Capabilities

None. Ledger persistence, readiness success criteria, and restart behavior retain their existing contracts.

## Impact

Future changes affect server diagnostics and readiness, CLI failure classification, Worker status evidence, and operations guidance. The design requires no database migration, new command, or upgrade-time manual action.
