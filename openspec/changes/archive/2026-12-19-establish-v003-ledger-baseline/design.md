## Context

The current chain reaches SQLite 0019 and PostgreSQL 0015. Startup can
apply some additive migrations on a recognized existing Ledger. The
[v0.0.3 cutover decision](../../../../docs/adr/0013-fresh-ledger-release-cutover.md)
moves both the public deployment and daily development to a new Ledger.
The existing
[startup guard](../2026-12-19-guard-ledger-startup/specs/run-ledger/spec.md)
describes the preceding chain. This change supplies the startup and
explicit migration rules for the new baseline.

## Goals / Non-Goals

- Establish the complete current schema on each backend and verify it
  before serving requests.
- Protect the old deployment, including its database, build, and ability
  to return to the original Ledger.
- Keep removal of old Event codecs, legacy RPCs, and installed endpoint
  compatibility as follow-up candidates. Keep existing Event, Reader,
  Command, and Delivery contracts on the new baseline.

## Decisions

### Create one baseline per backend

Use SQLite migration 0020 and PostgreSQL migration 0016. Create the final
relations directly with the required initial rows. Preserve final column
types, defaults, constraints, indexes, Team name projection triggers and
their functions, Event sequence allocation, and required singleton or
usage rows. The old chain is a disposable comparison input. Its row
backfills and table-copy steps serve the previous chain. Keep the
planning decision on migration numbers separate from Event schema
versions and wire identifiers.

Record the baseline version, success flag, and checksum using the existing
SQLx history contract. For this release, the expected history is exactly
one successful matching entry. Create the history table, schema, and
initial rows within the same transaction and commit them together.
Freeze the baseline before keeping the first database created with it.

### Classify under the lock

Use the storage adapters' migration and writer locks. SQLite inspects
its database after `BEGIN IMMEDIATE`. PostgreSQL applies locked
classification after it has bound the connection to the deployment
target. Explicit migration goes through the same checks.

### Bind the PostgreSQL deployment target once

Resolve the database from the effective PostgreSQL connection options,
including the driver's normal database default, and verify it on the
connected server with `current_database()`. When no path is configured
and PostgreSQL applies its built-in `"$user", public` default, select the
schema named by the current role if it exists and the role has `USAGE`.
Otherwise select `public` if it is usable. After selecting a schema,
check that target as a Ledger even if another schema is empty.

For an effective path configured by the connection or deployment, take
its first declared application schema before PostgreSQL filters missing
or inaccessible entries. Resolve a leading `"$user"` to the current
role. Reject an empty, ambiguous, system or temporary target, or a
selected namespace that is absent or inaccessible. If the target
cannot be determined safely, require an explicit schema before writing.
`current_schema()` alone cannot distinguish a missing configured first
entry from successful selection of a later one. Use the existing
PostgreSQL connection settings for selection.

Verify the database and selected namespace on every new pool connection
before exposing it to runtime SQL, including replacement connections.
Use the same pool construction boundary for startup, explicit migration,
and runtime. Bind catalog checks and relation references to the selected
namespace. Where SQLx uses unqualified history names, isolate lookup and
creation to the fixed namespace and prevent temporary or secondary
objects from resolving as Ledger tables. Use qualified permanent
references or pin equivalent resolution for runtime SQL, including
sequences. Bind the Team name projection trigger to the function in the
selected namespace and the function's Ledger references to that same
namespace independently of the caller's session path. A connection that
fails verification cannot perform Ledger reads or writes.

| Locked state | Action |
|---|---|
| Empty, with no history, old compatibility metadata, or user schema objects in the target | Apply the baseline and record success atomically. |
| One valid baseline history entry and the required baseline objects | Verify and open. |
| Earlier chain, other user objects without the baseline, failed or incomplete history or schema, wrong schema, or checksum mismatch | Refuse before any DDL, row change, or history write. SQLite can complete normal journal recovery. |

Reuse the existing typed migration diagnostics. For a recognized previous
Ledger, direct the operator to open it with its original build and point
the new build at a separate empty database. Keep distinct diagnostics for
a bad target, bad history, and a startup timeout. The successful
history record and required baseline schema are the existing-database
checks. The required schema covers every object the baseline supplies
for supported runtime operations, including tables first opened after
startup. For example, Report submission and later reads depend on
`azami_report_content`. Use the baseline DDL as the source for that
contract. Verify required objects and fixed seed keys under the
migration lock. Compare the complete schema and initial values in the
acceptance suite.
The baseline omits `azami_ledger_compatibility.minimum_generation` and
its old compatibility table. Exclude that table from equivalence with
the preceding chain. Keep the Event registry and Reader lease tables
and behavior. In-use enrollment state and the Message usage byte count
can legitimately differ from their initial values.

### Compare the cutover schema

For the coordinated code-enrollment cutover, compare both backends against
a clean database built from the preceding chain. In addition to the
minimum-generation metadata exclusion, limit authentication differences
to these removals and their dependent constraints and indexes:

- `azami_worker_registrations.pairing_digest`
- `azami_worker_registrations.pairing_expires_at_ms`
- `azami_enrollment_control.static_worker`

Keep `azami_enrollment_retired_static (id)` in the required schema and the
comparison. SQLite 0020 and PostgreSQL 0016 create it empty. On the new
Ledger, each successful backup-recovery reset records the predecessor
bootstrap authority in the same transaction as the replacement and
registry invalidation. Later resets reject every retired bootstrap ID.
Old rows remain with the original Ledger. Static Worker handling on the
table is retired with Stage 3 of `use-code-enrollment-only`.

Keep Worker bearer digests and revocation state, the code-enrollment
registry and its required seed, and the current short-reference and
replay structures in the comparison.

### Keep the startup deadline and replay boundary

The SQLite fresh path already uses the remaining absolute time after
waiting for the lock. Keep the same deadline through checks and DDL and
remove the combined migration estimate and SQLite exception needed by the
old chain. A deadline reached before commit leads to an awaited rollback.
An already-started commit or rollback runs to its result. A lost commit
acknowledgment leaves initialization unresolved. Close the uncertain
connection, then classify the same target under its migration lock on
a new connection within the applicable deadline or on the next
invocation. A complete baseline establishes commit. An empty target can
still be initialized under the normal rules. Refuse any other state
without writing. Readiness follows verified initialization and existing
Server admission.

Keep the PostgreSQL startup estimate check for its single baseline and
its existing lock and statement timeout handling. Preserve the current
pre-admission rejection behavior. Treat a deadline before commit as a
rollback on both adapters. Explicit migration uses the same locked
classification and atomicity.

Keep the Command result range, actor/intent checks and original outcome.
Audit current keyed writers on both adapters so their Events and range
commit atomically. On the new baseline a recorded ID with a missing
range is a refusal. The single-Event fallback applies only to the
pre-baseline Ledger with its matching build. Verify an existing eligible
Task reoffer separately from exact-ID command recovery. A range lookup
miss must be distinguished from an unused ID before any new write. The
normal exact-ID reconciliation path stays in use. Preserve the supported
Worker modes, including Windows generation-only and Worker connections
without observation. A matching schema carries no additional requirement
for a Worker capability that its mode legitimately omits.

## Risks / Trade-offs

- A single script can omit a constraint, trigger, or initial row from the
  old chain. Compare normalized catalog/schema definitions and seed rows
  on each backend against a fresh database produced by the preceding
  chain. Exercise Event allocation, Team name allocation and release,
  and a representative Task, Report and Message after reopen.
- A database can have a valid baseline and still belong to the wrong
  deployment. Check the effective database, schema or file, and client
  origin during the cutover, including environment and service overrides.
- A fresh Ledger starts an independent history. Old Teams, seats, Tasks,
  Reports, Messages, registrations, and pending Deliveries stay with the
  archived Ledger. Recreate only the work that should continue.

## Migration Plan

Mainline integration and daily deployment are separate decisions.
Prepare matching artifacts and verify them on isolated SQLite and
PostgreSQL destinations. Keep the daily Server on its original build
and Ledger until the maintainer approves the cutover window, effective
destination, and rollback point.

1. Stop new writes. Use the original deployment and original IDs to
   settle uncertain Commands and Deliveries. Verify the old Workers,
   Server, and automatic restarts have stopped.
2. Preserve the old build, effective settings and origin, credential and
   enrollment context, and Ledger as one unit. Restore its backup into
   an isolated destination and read its history with the original build.
3. Select a separate empty database or SQLite file using the existing
   [cutover guide](../../../../docs/operations/upgrade-v0-0-3.md). Verify
   the effective target and bring the matching Server to Ready. At the
   new HTTPS origin, request the first Client enrollment code and have
   a local Server administrator approve it. Complete enrollment and
   confirm the saved Client credential is selected at that origin.
   Verify an authenticated Operator read, then register and connect the
   new Workers.
4. Verify seating, a Task through Result, and a Message on the new
   deployment. Resume writes after these checks pass. Old IDs and
   unresolved Deliveries remain with their original deployment.
5. To roll back, stop accepting new work and settle uncertain operations
   with the new build and their original IDs while that deployment can
   still reconcile them. Follow the guide's
   [rollback procedure](../../../../docs/operations/upgrade-v0-0-3.md#roll-back-deliberately)
   for unresolved work and any recovery cutoff. If an outcome remains
   unknown, record it with the new deployment and obtain acceptance of
   the unresolved work before reverting. Verify that the new Workers,
   Server, and automatic restarts have stopped, then preserve the new
   Ledger and client state separately. Restore the original build,
   database, effective settings, and credential and enrollment context.
   Verify readiness and the expected connections on the original side
   before resuming work there. Writes and uncertain outcomes stay with
   their originating deployment.

### Apply and archive the specifications

The preceding startup guard's ordinary additive admission and SQLite
combined-bound exception apply only to the old chain. For a v0.0.3
baseline build, this change governs startup and explicit migration. Merge
the scope clarification to the startup guard first or with this change.
Archive the implemented startup guard and apply its qualified delta
before archiving the baseline change. Apply the baseline requirements
and its replay amendment to the consolidated Run Ledger spec together
after implementation and validation. This sequence keeps both historical
and current behavior explicit without tying mainline to the operational
cutover date.
