## Why

An incorrect database setting can point the Server at somebody else's data.
The development Server also needs to resume active Teams after replacement.

## What Changes

- Initialize an empty destination. Recognize an existing Ledger by its
  migration versions and checksums. Refuse other destinations before applying
  migrations and explain the next step.
- Use the same rules at startup and during explicit migration.

## Capabilities

### Modified Capabilities

- `run-ledger`: Recognize a Ledger from its existing migration history.

## Impact

The Server, storage adapters, diagnostics, and cutover guidance change.
