## Context

The current chain reaches SQLite 0019 and PostgreSQL 0015. Startup can
apply some additive migrations on a recognized existing Ledger. The
[v0.0.3 cutover decision](../../../docs/adr/0013-fresh-ledger-release-cutover.md)
moves both the public deployment and daily development to a new Ledger.
The existing
[startup guard](../guard-ledger-startup/specs/run-ledger/spec.md)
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
its database after `BEGIN IMMEDIATE`. PostgreSQL resolves the effective
database and schema using the deployment's connection settings and keeps
that target on the locked migration connection. Use qualified catalog
and history reads or isolate name resolution to that schema for SQLx
operations. Confirm the same target for inspection, history, and DDL
inside the lock. Reject a missing or ambiguous target, and prevent a
temporary or secondary schema from satisfying its object or history
checks. This also applies to explicit migration.

| Locked state | Action |
|---|---|
| Empty, with no history, old compatibility metadata, or user schema objects in the target | Apply the baseline and record success atomically. |
| One valid baseline history entry and the required baseline objects | Verify and open. |
| Earlier chain, other user objects without the baseline, failed or incomplete history or schema, wrong schema, or checksum mismatch | Refuse before any DDL, row change, or history write. SQLite can complete normal journal recovery. |

Reuse the existing typed migration diagnostics. For a recognized previous
Ledger, direct the operator to open it with its original build and point
the new build at a separate empty database. Keep distinct diagnostics for
a bad target, bad history, and a startup timeout. The successful
history record and required objects are the existing-database checks.
Compare the complete schema in the acceptance suite.

### Keep the startup deadline and replay boundary

The SQLite fresh path already uses the remaining absolute time after
waiting for the lock. Keep the same deadline through checks and DDL and
remove the combined migration estimate and SQLite exception needed by the
old chain. A deadline reached before commit leads to an awaited rollback.
An already-started commit or rollback runs to its result. Readiness
follows successful initialization and existing Server admission.

Keep the PostgreSQL startup estimate check for its single baseline and
its existing lock and statement timeout handling. Preserve the current
pre-admission rejection behavior. Treat a deadline before commit as a
rollback on both adapters. Explicit migration uses the same locked
classification and atomicity.

Keep the Command result range and actor/intent checks. On the new
baseline a recorded ID with a missing range is a refusal. A range lookup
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
and Ledger until the maintainer approves the cutover window and
destination.

1. Use the original deployment to settle uncertain Commands and
   Deliveries with their original IDs. Pause new work and stop the
   Workers, Server, and automatic restarts.
2. Preserve the original build, configuration, effective origin, and
   Ledger as a unit. Take a consistent backup and verify a restore
   against that build in isolation. Preserve the matching local service
   and registration context for rollback.
3. Select a separate empty database or SQLite file using the existing
   [cutover guide](../../../docs/operations/upgrade-v0-0-3.md). Verify
   the effective target and start the matching Server, Workers, and CLI.
   Check readiness and required Node connections. Register and seat the
   intended participants, then verify a Task through Result and a
   Message before resuming work.
4. To roll back, pause the new writers and retain the new Ledger
   separately. Restore the original build, database and configuration,
   then verify readiness and reconnect the original clients. Writes in
   the two Ledgers stay with their own deployment.
