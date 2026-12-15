## Why

The v0.0.3 cutover requires a fresh Ledger, but v0.0.2 and current
development Ledgers can have identical migration metadata. Startup needs a
positive admission check before it can change an existing database.

## What Changes

- **BREAKING**: Refuse an unrecognized existing Ledger before migration or
  serving. Allow an empty database, a Ledger already admitted for this
  build, or a development Ledger with verified reuse approval.
- Give the Operator a way to record a deployment-specific reuse decision
  after verifying development provenance, a backup, and candidate replay.
- Explain refusals with a typed reason and a safe next action.

## Capabilities

### Modified Capabilities

- `run-ledger`: Define the admission and preservation requirements for
  startup and explicit migration.

## Impact

The server configuration, SQLite and PostgreSQL storage adapters, and CLI
diagnostics participate in the change. The rollout policy is in
[ADR 0012](../../../docs/adr/0012-fresh-ledger-release-cutover.md).
