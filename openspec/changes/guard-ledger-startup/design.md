## Decision

Initialize an empty destination. Open an existing Ledger when its migration
history matches the known versions and checksums. Refuse other destinations
before applying migrations, distinguishing an unrecognized database from a
Ledger with mismatched or newer history.

Check inside the existing migration lock. PostgreSQL uses the selected
schema. SQLite handles normal journal recovery when opening the file.
Migration policy still determines which pending changes may run at startup.

Compatible histories can belong to either v0.0.2 or a development build.
The public v0.0.3 cutover uses a separately verified fresh destination.
