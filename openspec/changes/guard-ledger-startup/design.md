## Context

Released and development Ledgers can share the same migration checksums
and generation. Those values check schema compatibility. They cannot
establish deployment provenance. The startup and explicit migration paths
currently enter the same storage migration planner.

## Goals / Non-Goals

Admit empty destinations, verified same-build restores, and explicitly
retained development Ledgers. Record successful admission so the same
server build can restart normally.
Keep backups and existing records intact. Importing v0.0.2 history and
supporting mixed builds are outside this change.

## Decisions

### Classify before writing

| Observed destination | Decision |
| --- | --- |
| Missing SQLite file or independently empty PostgreSQL application schema | Initialize a fresh Ledger. An initialized schema with zero Events counts as existing. |
| Ledger instance with a valid admission marker and matching deployment record for this exact server executable | Open it using the existing migration and reader checks. |
| Restored Ledger with verified recovery approval for its original executable | Re-admit the verified snapshot at this target with a new admission ID. |
| Existing development Ledger with matching reuse approval for a development executable | Validate its migration history and readable Events, then apply any allowed migrations and record admission in the same transaction. |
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
Require a new admission decision. A restore can preserve the
SQLite file identity or replay the same PostgreSQL catalog identities.
The restore procedure invalidates admission even when physical identity
provides no signal. Ledger backups and restores exclude the admission
record.

### Persist deployment state across container replacement

For direct installs, use an owner-only deployment state directory that
survives process replacement and host restart. For reference containers,
`deploy/compose.ledger-state.yaml` mounts a dedicated host directory
read-write at `/var/lib/azami` and sets `AZAMI_STATE_DIR` to that path.
The directory is provisioned for the service UID/GID, mode `0700`, with
records mode `0600`. Keep configuration and TLS mounts read-only.
Use the same state mount and image for a one-off `server migrate` and
for `server start`, including when the original container is removed.
Container identity is irrelevant to admission. Recreating a container
with the same executable, database instance, and state continues without
Operator approval. Missing or inaccessible state cannot authorize an
existing Ledger. The [operations guide](../../../docs/operations/server.md#persist-ledger-admission-state)
shows the deployment setup.

### Check admission before persistent changes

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
   candidate's channel. Release candidates and stable builds start with
   an empty database or use the dedicated same-build recovery path for
   their own previously admitted Ledger.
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

### Define the logical snapshot

Use one versioned SHA-256 digest for backup capture, restore inspection,
and the locked pre-write recheck. Cover these durable tables on both
backends:

| Table | Content covered |
| --- | --- |
| `azami_ledger_events` | All Event rows, including ordering, actor fields and payloads |
| `azami_report_content` | Report bodies and their redaction and retention metadata |
| `azami_ledger_command_results` | Command IDs and their saved Event ranges |
| `azami_ledger_active_events` | Activated Event kinds and versions |
| `azami_ledger_compatibility` | The singleton record and its minimum supported generation |
| `azami_worker_registrations` | Worker registration and revocation state |
| `_sqlx_migrations` | Applied migration versions, checksums and success status |

Read all covered rows from one consistent snapshot. Frame table and column
identities and typed values unambiguously, including NULLs, and order rows
by primary key. A required table that cannot be read fails verification.
Keep the digest independent of physical storage identity and SQL dump
ordering. Reader leases are transient. Check the admission marker and
destination identity separately under the admission contract. Emit only
the digest, with no row values in evidence or diagnostics. Replay remains
a separate check on the verified snapshot.

During restore inspection and again under the writer lock before any
admission write, read the effective next Event sequence without consuming
a value. For PostgreSQL, use the identity sequence state, including
whether its current value has been issued. For SQLite, use the
AUTOINCREMENT high-water mark and the existing row maximum. Require a
valid next value above every existing Event sequence, or a valid initial
value for an empty table. Refuse recovery if the check fails.

### Capture recovery evidence during backups

Use the normal SQLite backup or PostgreSQL dump procedure. Stop writers
before copying the Ledger and keep them stopped through evidence capture.
Run the admitted executable with the original deployment configuration
and state directory:

```sh
azami --json server migrate --check --config "$source_config" --record-backup "$backup"
```

The read-only check requires the matching marker and serving state on the
source. It emits a JSON record tying the completed artifact's SHA-256 to
the source's logical snapshot digest, admission ID, executable digest,
and backup cutoff captured in that same stopped interval. A copied
marker or a source with missing admission state cannot produce a record.
The backup procedure saves successful output in the protected backup
archive alongside the artifact and exact executable or pinned image
reference, separate from the serving state. The source can resume normal
writes after the artifact and record are saved. Then restore the artifact
to a disposable target and run the recovery check below. Treat the backup
as recoverable after that check succeeds. A cutover still requires a
verified backup before replacement. No approval is needed for backup
capture or verification.

### Re-admit a verified backup with its original executable

Stop the writers and restore to a separate target. For same-target recovery,
invalidate the old outside admission record first. Pass the archived
artifact and record explicitly to the original executable:

```sh
azami --json server migrate --check --config "$restore_config" \
  --backup-artifact "$backup" --backup-record "$backup_record"
```

The check hashes the artifact, verifies the record against the original
executable, restored marker and logical snapshot, checks replay, and
produces a draft for the restored target and storage incarnation. It
does not need the source's serving state. Both recovery inputs are
required together. They and `--record-backup` are check-only options, and
capture and recovery cannot be combined. The deployment owner approves
the draft, including the backup cutoff. Use a distinct `same_build_restore`
approval kind under the protected approval setting. Require the exact original
executable digest at inspection and admission, including for RC and stable
builds. A newly made backup of an unrecognized Ledger is insufficient.
This path cannot import v0.0.2 history or adopt a development Ledger into
a public release.

Use the same locked pre-write recheck and reader fence as regular
admission. Issue a fresh admission ID and outside record. Preserve Ledger
Events, command results, and migration history. Recovery consumes a
verified, already-restored snapshot. It performs no restore or format
upgrade itself.

### Refusal and recovery

Use `ledger_startup_refused`, exit 1, and `retry_safe: false`. State that
Ledger admission stopped and give the next action for its reason.

| Reason | Next action |
| --- | --- |
| Unrecognized existing Ledger or a release executable targeting another build's Ledger | Select a separate empty database. |
| Missing admission state after a restore | Run the read-only check with the same configuration, original executable, archived backup artifact and backup record before requesting recovery approval. |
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
