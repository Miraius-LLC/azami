## Decision

Both Server startup and explicit migration enter through the same storage
guard. Recognize freshly initialized Ledgers by a fixed format marker.
Validate migration history using the existing migration plan. Recheck
the target and the marker under the migration lock before applying it.
Publish the marker as part of the first successful migration transaction.

PostgreSQL pins the effective application schema for migration and serving
connections. Reject an empty first schema if a later schema contains a
Ledger. Keep the marker in the migration table's catalog metadata.

SQLite uses the [application ID](https://www.sqlite.org/fileformat2.html#application_id)
to recognize its file before SQLite can write during journal recovery.
Check the same file and marker again under the migration lock. Build a
missing database in a private sibling temporary file, close it, and publish
it without replacing anything at the configured path. Refuse orphan
journals at an absent destination. An interrupted bootstrap leaves the
configured name available for a later attempt.

The marker identifies the format. Deployment selection and the decision
to replay work after restoring a backup stay with the Operator.
