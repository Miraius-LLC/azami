## Why

The v0.0.3 cutover requires a fresh Ledger, but v0.0.2 and current
development Ledgers can have identical migration metadata. Startup needs a
positive admission check before it can change an existing database.

## What Changes

- **BREAKING**: Refuse an unrecognized existing Ledger before migration or
  serving. Allow an empty destination, the same Ledger instance already
  admitted for this build, an approved same-build recovery, or an approved
  development-to-development reuse.
- Produce a structured approval draft from verified development provenance,
  backup, and replay evidence so the Operator can approve the target and
  candidate without copying identifiers by hand.
- Persist the protected admission record across process and container
  replacement, including one-off migration containers.
- Explain refusals with a typed reason and a safe next action.

## Capabilities

### Modified Capabilities

- `run-ledger`: Define the admission and preservation requirements for
  startup and explicit migration.

## Impact

The server configuration, SQLite and PostgreSQL storage adapters, and CLI
diagnostics participate in the change. The rollout policy is in
[ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md).
