## Decisions

Configure the persistent WAL mode after Ledger admission and before Server
readiness. SQLite requires the journal switch outside the migration
transaction. Serialize SQLite startup in the Server process through that
switch. A deployment runs one Server per SQLite Ledger. Keep the existing
startup deadline and SQLite's current
synchronous setting and the existing writer transaction boundaries.
Explicit migration does not set the journal mode. A failed admission does
not switch the journal mode. WAL requires a writable local directory for
the Ledger and its sidecar files.

Use one disposable file fixture for tests that use the ordinary Ledger
connection. Keep specialized journal, SQL-only, and pinned-connection
tests on their explicit setup. In deferred recovery, keep the first
cancellation before the due check and keep the due-time and Event assertions.

## Alternatives

Shortening individual read transactions would leave other readers able to
block commit and would alter snapshot boundaries. A longer busy timeout
would still block the writer behind a suspended reader.
