## Decision

Initialize an empty destination. Open an existing Ledger when its migration
history matches the known versions and checksums. Refuse other destinations
before applying migrations, distinguishing an unrecognized database from a
Ledger with mismatched or newer history.

Check and apply inside the existing migration transaction and lock.
Map an insufficient remaining startup budget to the timeout guidance.
For the SQLite startup exception and its deadline, see the
[fresh initialization scenario](specs/run-ledger/spec.md#scenario-initialize-a-fresh-sqlite-ledger-within-the-startup-deadline).
The existing migration policy still determines when explicit migration is required.
PostgreSQL uses the current schema from the configured search path.
SQLite handles normal journal recovery when opening the file.
Migration policy still determines which pending changes may run at startup.

Compatible histories can belong to either v0.0.2 or a development build.
The public v0.0.3 cutover uses a separately verified fresh destination.
