## Why

A restarted server needs the same Run and Assignment state it had before
restart. The first ledger slice proves this using a persistent SQLite file.

## What Changes

- Append and read lifecycle events with the ADR 0004 envelope.
- Rebuild Run and Assignment state from the stored events.
- Return the original lifecycle result for a matching command retry.
- Return an explicit unsupported-backend error for the PostgreSQL ledger API.

## Capabilities

### New Capabilities

- `run-ledger`: Durable lifecycle event ordering and projection replay.

### Modified Capabilities

## Impact

Formation domain types and the storage adapter. Content retention, redaction,
recall, and server command integration are outside this slice.
