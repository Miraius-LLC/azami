# Proposal

## Why

A Ledger writer can hold up unrelated requests, and existing timeout logs identify the delayed request without identifying the writer. Operators need to correlate slow acquisition with a long hold in the Server log.

## What Changes

- Report Ledger writer acquisition and hold durations at or above one second on SQLite and PostgreSQL.
- Identify the writer entry and distinguish confirmed COMMIT, confirmed ROLLBACK and an unconfirmed end.
- Use best-effort structured diagnostics without database values or logging backpressure on writes.

## Capabilities

### New Capabilities

### Modified Capabilities

- `run-ledger`: Expose slow writer acquisition and hold diagnostics without changing Ledger semantics.

## Impact

Storage transaction instrumentation and Server operational logs. Ledger schema, protocol, CLI commands and configuration keep their existing contracts.
