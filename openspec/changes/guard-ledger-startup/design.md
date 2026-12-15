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
| Missing SQLite file or independently empty PostgreSQL application schema | Initialize a fresh Ledger. An initialized schema with zero Events counts as existing. |
| Ledger instance with a valid admission marker and matching deployment record for this exact server executable | Open it using the existing migration and reader checks. |
| Existing development Ledger with matching reuse approval for a development executable | Validate its migration history and readable Events, then apply any allowed migrations and record admission in the same transaction. A release candidate or stable executable requires a separate empty destination for its first admission. |
| Any other existing destination | Refuse without persistent writes, including when provenance, approval, or inspection is uncertain. |

For PostgreSQL, resolve the effective schema search path before any write.
Inspect every application schema on that path for Azami relations, including
schemas after the first. An empty first schema with an existing Ledger later
on the path is an ambiguous existing destination and is refused. Pin the
selected application schema for migration, reader registration, and runtime
queries on every pooled connection. Give Ledger relations a single
resolution scope with no fallback or temporary-schema shadowing. Use the
same scope for the read-only check. Refuse if the effective path cannot be
verified.

### Bind admission to a database instance

Store a singleton Ledger marker containing a format revision, a random
admission ID, and the admitted executable's SHA-256 digest. Pair it with an
owner-only record outside the database backup, in the deployment state
directory. That record binds the admission ID to the effective target and
its storage incarnation. For SQLite, use the canonical file path and
opened-file device and inode. For PostgreSQL, bind the server destination,
database and schema catalog identities, and the admission relation's
physical identity. Reject an unknown or unavailable identity. Keep both
records free of credentials.

Stage the outside record before committing initialization or approval, and
accept a staged record only if its complete identity matches the committed
marker. Preserve the previous pair on transaction failure. Never recreate
the outside record solely from a marker found in an existing database. A
same-build restart with the matching pair needs neither a snapshot scan
nor Operator action.

Database-only copies lack the corresponding record for their destination.
A new file or recreated PostgreSQL relation changes the observed storage
incarnation. A supported restore uses a separate destination or invalidates
the outside admission record before restoring at the original destination.
Require a new development reuse decision. A restore can preserve the
SQLite file identity or replay the same PostgreSQL catalog identities.
The restore procedure invalidates admission even when physical identity
provides no signal. Ledger backups and restores exclude the admission
record.

Share admission between `server start` and `server migrate`. Inspect the
effective destination read-only before file creation, persistent SQLite
PRAGMAs, metadata initialization, migrations, or reader registration.
Recheck against the actual database under the existing backend migration
lock before the first persistent change. Create a missing SQLite target
exclusively or reclassify it if another process wins the race. A changed
target or snapshot requires fresh validation. Use the already inspected
connection or a verified handle to the same database. No force, reset, or
automatic restoration path is introduced.

### Fence admission and reader registration

Advancing the marker and its admission ID requires the Ledger writer lock.
While holding it, refuse the advance if any live reader belongs to a
different build or admission ID. Treat a live reader without an attributable
identity as a blocker. Check expiry using the same database clock used for
reader leases. Existing readers retire or expire through the normal path.

Startup carries the exact admission ID and build it observed into reader
registration. Under the same writer lock, registration compares the
current marker and scoped destination against that expected admission
before inserting a reader or activating Event versions. Refuse if another
startup or explicit migration replaced the marker after admission. A
successful registration records its identity in the reader lease. This
serializes the two outcomes: a registered reader blocks a competing
advance, and a committed advance blocks a stale registration. Keep the
existing schema, codec, and migration checks at both boundaries.

### Record development reuse

1. Use one repeatable deployment procedure to stop old writers, preserve
   source development provenance, back up the Ledger, and verify a
   disposable restore. Use deployment records to establish the source
   development build and the candidate's own build metadata to establish
   that it is a development build. An approval file cannot declare the
   candidate's channel. Release candidates and stable builds require
   a fresh Ledger for first admission.
2. Run `azami --json server migrate --check --config SERVER_TOML` with the
   candidate and the same configuration as the intended startup. The
   procedure also checks replay on the disposable restore. Compare the
   structured logical snapshot digests and carry the captured target,
   storage incarnation, source provenance, backup and replay evidence, and
   candidate digest into one approval draft. The deployment procedure
   assembles the draft directly from the check output and existing records
   without transcribing values. The read-only check performs no
   initialization, migration, registration, or approval.
3. The deployment owner approves the exact target and candidate in the
   draft. The Operator saves that decision in an owner-only file referenced
   by `ledger_reuse_approval` in the server config. The startup check
   verifies the approved content and identity again. Keep the decision with
   deployment records and retire the config reference after admission.
   Machine checks cover evidence collection and comparison. The human
   decision is whether to adopt that target with that candidate.

### Refusal and recovery

Use `ledger_startup_refused`, exit 1, and `retry_safe: false`. State that
Ledger admission stopped and give the next action for its reason.

| Reason | Next action |
| --- | --- |
| Unrecognized existing Ledger or release candidate targeting a development Ledger | Select a separate empty database. |
| Approval, snapshot, or destination mismatch | Run the read-only check against the same deployment configuration and reconcile the approval. |
| Ambiguous PostgreSQL schema path | Select one isolated application schema and verify the intended database with the read-only check. |
| Live reader blocks replacement or admission changed before registration | Verify and stop the other server where appropriate, then check the same configuration before retrying. |

Carry the safe config selector into the read-only command in
`next_commands`. If it cannot be rendered safely, use migrate help and
ask the Operator to supply the same config. Omit connection credentials,
raw database errors, stored data, and approval details. Existing typed
schema and migration diagnostics continue after admission.

## Risks / Trade-offs

Snapshot verification can scan a large Ledger. Keep it on the one-time
approval path and the explicit read-only check. If a validated replacement
exceeds the startup budget, use explicit migration with the same approval
and admission checks. Treat the protected configuration and backup records
as the Operator trust boundary. A legacy database stamped by hand or an
approval inferred from matching migrations defeats the purpose of the check.
