## Why

An incorrect database setting must never cause startup to initialize or
change an unrecognized existing Ledger. The v0.0.3 cutover starts fresh.

## What Changes

- Mark new Ledgers and reject unrecognized destinations before writes.
- Use the existing migration checks and locks for startup and explicit migration.
- Preserve unattended startup, crash recovery, and supported migration.

## Capabilities

### Modified Capabilities

- `run-ledger`: Identify the Ledger before any application writes.

## Impact

The Server, storage adapters, diagnostics, and operating guide change.
Routine admission uses schema metadata and existing migration history.
