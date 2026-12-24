## Why

With SQLite's rollback journal, a Ledger reader can delay a Task
cancellation until its commit fails. Shared-cache memory fixtures also
fail with table locks that a normal file-backed deployment does not use.

## What Changes

- Open file-backed SQLite Ledgers with a private cache and enable WAL
  after startup admits the destination.
- Use disposable private-cache WAL files for shared Ledger test fixtures.
- Preserve PostgreSQL behavior, write durability, and existing deadlines.

## Capabilities

### Modified Capabilities

- `run-ledger`: File-backed SQLite runtime journal and read/write overlap.

## Impact

Storage, Server startup, SQLite operations, and test fixtures.
