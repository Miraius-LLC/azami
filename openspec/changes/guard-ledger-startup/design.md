## Context

Released and development Ledgers can share the same migration checksums
and generation. Those values check schema compatibility. They cannot
establish deployment provenance. The startup and explicit migration paths
currently enter the same storage migration planner.

## Goals / Non-Goals

Admit empty destinations and explicitly retained development Ledgers.
Record successful admission so the same server build can restart normally.
Keep backups and existing records intact. Importing v0.0.2 history and
supporting mixed builds are outside this change.

## Decisions

### Classify before writing

| Observed destination | Decision |
| --- | --- |
| Missing SQLite file or empty database namespace | Initialize a fresh Ledger. An initialized schema with zero Events counts as existing. |
| Ledger with a valid admission marker for this exact server executable | Open it using the existing migration and reader checks. |
| Existing development Ledger with matching reuse approval | Validate its migration history and readable Events, then apply any allowed migrations and record admission in the same transaction. |
| Any other existing destination | Refuse without persistent writes, including when provenance, approval, or inspection is uncertain. |

Store a singleton admission marker in the Ledger with a format revision and
the admitted executable's SHA-256 digest. Write it with successful
initialization or approved migration. Leave the previous marker intact if
that transaction fails. A same-build restart uses the marker without
scanning every row. Migration checks, timeout budgets, and reader admission
remain in force. Check reader compatibility before changing an existing
destination and register the reader only after storage admission succeeds.

Share admission between `server start` and `server migrate`. Inspect the
effective destination read-only before file creation, persistent SQLite
PRAGMAs, metadata initialization, migrations, or reader registration.
Recheck against the actual database under the existing backend migration
lock before the first persistent change. Create a missing SQLite target
exclusively or reclassify it if another process wins the race. A changed
target or snapshot requires fresh validation. Use the already inspected
connection or a verified handle to the same database. No force, reset, or
automatic restoration path is introduced.

### Record development reuse

1. The deployment owner authorizes the replacement. The Operator stops the
   old writers, records the development build and Ledger provenance from
   deployment records, and verifies a consistent backup by restoring a
   disposable copy. A match on migrations alone is insufficient evidence.
2. Add a read-only `azami server migrate --check --config SERVER_TOML`
   mode. Run the candidate against the disposable restore to check migration
   history and validate replay of retained Events. Inspect the stopped
   destination with the same mode and verify that its logical snapshot
   matches the backup. A check never initializes a database, registers a
   reader, or approves reuse. Keep its local evidence out of server logs.
3. The Operator records the decision in a protected file on the server
   host referenced by a `ledger_reuse_approval` setting in the deployment
   config. Record the approval identity, source development build and
   provenance reference, verified backup and replay evidence, resolved
   database identity, snapshot digest, and candidate executable digest.
   Keep credentials and raw Ledger data out of this file. Use a stable
   logical digest covering migration metadata and retained Ledger data.
   The approval matches both the effective target and its content, so a
   different database or a different restore at the same path needs a new
   decision. Once admission succeeds, retain the approval with deployment
   records and remove its config reference. A later build needs its own
   decision.

### Refusal and recovery

Use `ledger_startup_refused` with a reason such as
`existing_ledger_unrecognized`, `reuse_approval_mismatch`, or
`ledger_inspection_unavailable`. Exit 1 with `retry_safe: false`.
State that Ledger admission stopped, explain the observed reason, and
direct the Operator to a separate empty database for v0.0.3 or a verified
development reuse decision. Offer the read-only check or command help in
`next_commands`. Omit connection credentials, raw database errors,
stored data, and approval details. Existing typed schema and migration
diagnostics continue after admission.

## Risks / Trade-offs

Snapshot verification can scan a large Ledger. Keep it on the one-time
approval path and the explicit read-only check. If a validated replacement
exceeds the startup budget, use explicit migration with the same approval
and admission checks. Treat the protected configuration and backup records
as the Operator trust boundary. A legacy database stamped by hand or an
approval inferred from matching migrations defeats the purpose of the check.
