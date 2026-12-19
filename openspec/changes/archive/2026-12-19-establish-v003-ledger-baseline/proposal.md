## Why

The v0.0.3 cutover starts public and daily development deployments on
fresh Ledgers with matching components. A single baseline per backend
makes that boundary explicit and gives the Server a way to reject an
accidentally selected old database before touching it.

## What Changes

- Establish SQLite baseline 0020 and PostgreSQL baseline 0016.
- Classify the locked destination before writing schema or migration
  history. Initialize an empty destination, reopen a matching baseline,
  or refuse the destination without modifying its data.
- Verify a disposable candidate before asking the maintainer to approve
  the daily deployment cutover. Preserve the old deployment as a
  restorable unit.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `run-ledger` defines the v0.0.3 startup, explicit migration, and
  deployment cutover boundary.

## Impact

The change affects storage initialization on both backends, startup
diagnostics, and the deployment guide. Old Event codecs, legacy RPCs,
and installed client-side compatibility remain independent follow-ups.
