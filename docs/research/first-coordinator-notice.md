# First coordinator notice

Picker requests a fixed guide while creating a Team from an enrolled Worker
and seating the opening pane as coordinator. The notice queue associates it
with the create Command ID and pins the original coordinator binding. It
creates no mailbox Message. The Worker renders the Team name and ID and
points the new coordinator to `azami skills show coordinator`.

Normal native delivery checks the binding at input admission and the Worker
verifies the selected native endpoint again before handoff. A changed or
missing session can receive no input. Reconciliation of a lost create reply
reads the committed Team without initiating a second guide. Guide failure
leaves Team creation successful and the popup gives the skill command for
manual recovery.

The notice table now references committed ledger commands. Existing notices
keep their original commands and bindings. PostgreSQL migration 0012 validates
the new foreign key. SQLite migration 0016 copies the notice table and rebuilds
its index. Both operations require an explicit server migration on existing ledgers.
