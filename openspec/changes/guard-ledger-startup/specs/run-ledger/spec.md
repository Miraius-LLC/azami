## ADDED Requirements

### Requirement: Admit the Ledger before startup changes

On SQLite and PostgreSQL, the server SHALL admit only an empty destination,
the same Ledger instance and build, a verified same-build recovery, or
approved development-to-development reuse. Startup and explicit migration
SHALL apply the same checks before persistent changes and record admission
atomically with any changes. Neither path SHALL clear a database or replace
existing Ledger records.

#### Scenario: Initialize and restart a fresh Ledger

- **WHEN** the server starts with an independently empty database
- **THEN** it initializes the Ledger and records admission for that build
- **AND** a restart of the same build on that instance needs no manual approval and preserves its Events and command results

#### Scenario: An empty PostgreSQL schema precedes a Ledger on the search path

- **WHEN** the first application schema is empty and a later schema on the effective search path contains a Ledger
- **THEN** the server refuses before modifying either schema

#### Scenario: Serve an admitted PostgreSQL schema

- **WHEN** PostgreSQL startup admits a destination
- **THEN** admission, migration, reader registration, and runtime Ledger access use the same selected schema
- **AND** runtime SQL cannot fall through to another schema

#### Scenario: Reject a released Ledger with a known schema

- **WHEN** the server starts or migrates an existing v0.0.2 Ledger with familiar migration metadata but no valid admission
- **THEN** it refuses the operation before any persistent change
- **AND** the Operator diagnostic identifies the admission stage, reason, and next step
- **AND** its retry safety is false and its output omits secrets and Ledger contents

#### Scenario: Refuse when the target changes during admission

- **WHEN** the inspected database or approved snapshot changes before the first persistent write
- **THEN** the server refuses the stale decision and leaves the database unchanged

### Requirement: Bind admission to the database instance

Same-build admission SHALL require a matching Ledger marker and protected
deployment record outside the database backup. Their identity SHALL bind
the target, storage incarnation, and exact executable. A restored Ledger
SHALL require readmission. Restore procedures SHALL use a separate target
or invalidate the deployment record before restoring in place.

#### Scenario: Reopen a copy or restore using the same executable

- **WHEN** the Operator opens a copy at another destination or restores the database at its original destination
- **THEN** the copied marker alone cannot authorize admission
- **AND** a supported restore requires a new decision even if the executable and Ledger contents match the previous installation

### Requirement: Capture recovery evidence from an admitted Ledger

Read-only backup capture SHALL require an admitted source and record the
artifact checksum and source snapshot before writes resume. The backup
procedure SHALL store the record independently of serving state.

#### Scenario: Capture evidence during a routine backup

- **WHEN** the Operator completes a backup while writes are paused and checks the admitted source with the artifact
- **THEN** the check produces a record binding the artifact to the source snapshot, admission ID, executable and cutoff for independent storage
- **AND** the source can resume writes after the backup and record are saved
- **AND** the recovery check can validate a disposable restore afterwards without approving it

### Requirement: Recover a verified Ledger with its original executable

Read-only recovery inspection SHALL verify the explicitly supplied backup
and record without source serving state. Recovery SHALL require a verified
restored snapshot, the original admitted executable, and approval for the
restored target and storage incarnation. Recovery SHALL preserve Ledger
contents and migration history.

#### Scenario: Recover an RC or stable Ledger

- **WHEN** the deployment owner approves a verified restored snapshot from an admitted RC or stable deployment and the Operator runs the original executable
- **THEN** the server admits that snapshot at the approved target with new admission records, even if the prior outside record was lost
- **AND** the next same-build restart needs no repeated approval

#### Scenario: Reject recovery without matching evidence

- **WHEN** the independently recorded backup, restored contents, original executable, or approved target fails to match
- **THEN** startup and explicit migration refuse before persistent Ledger changes

#### Scenario: Reject a restore with missing durable content

- **WHEN** a restored snapshot has the original Events but lacks a report body or a saved command result recorded in the backup snapshot
- **THEN** the read-only recovery check refuses to produce an approval draft
- **AND** admission refuses before persistent changes if the loss occurred after inspection

#### Scenario: Reject changed compatibility metadata

- **WHEN** the restored compatibility generation floor differs from the backed-up snapshot
- **THEN** recovery verification refuses the restore before persistent writes

#### Scenario: Verify Event allocation after restore

- **WHEN** recovery is inspected and again before any admission write
- **THEN** the server checks without advancing the allocator that the next Event sequence is above all existing Event sequences
- **AND** it refuses before persistent changes if that check fails
- **AND** after successful recovery the next ordinary append allocates a sequence above the restored Events

### Requirement: Preserve admission state across container replacement

The reference container deployment SHALL keep the owner-only admission
state on durable storage outside the container writable layer. Startup and
explicit migration for that deployment SHALL use the same state location.

#### Scenario: Migrate once and recreate the container

- **WHEN** the Operator initializes the Ledger with a disposable migration container and later recreates the server container from the same exact image
- **THEN** all containers use the same protected state and Ledger instance
- **AND** startup and recreation reach readiness without new approval

### Requirement: Serialize admission changes with reader registration

The Ledger writer lock SHALL protect both marker advancement and reader
registration. Advancement SHALL refuse while a live reader belongs to
another build or admission, or its identity is unknown. Registration SHALL
verify the exact expected admission under that lock before inserting a
reader or activating Event versions.

#### Scenario: Reader registration wins the race

- **WHEN** a reader registers under the current admission before another build advances it
- **THEN** the competing startup or migration refuses the advance without changing the marker

#### Scenario: Marker advancement wins the race

- **WHEN** another startup or explicit migration advances admission after an earlier process checked it but before that process registers
- **THEN** the earlier process stays unready and adds no reader or activation records

### Requirement: Require evidence for development Ledger reuse

The storage admission boundary SHALL require an Operator approval backed
by verified development provenance, a restorable backup, and candidate
replay evidence. Approval SHALL bind the database instance, its inspected
contents, and the exact development candidate. Read-only inspection SHALL
provide structured evidence for a reusable approval draft without manual
transcription. A matching schema by itself SHALL NOT confer approval.

#### Scenario: Reuse an approved development Ledger

- **WHEN** the Operator verifies the backup and candidate replay, records a reuse decision, and starts the approved build against the exact inspected Ledger
- **THEN** the server preserves recorded work and admits it for that build after normal migration and reader checks

#### Scenario: Preserve the database after read-only inspection

- **WHEN** the Operator checks a database to gather reuse evidence
- **THEN** the check returns structured target, compatibility, and snapshot evidence without initializing, migrating, registering a reader, or granting approval

#### Scenario: A release attempts to adopt a development Ledger

- **WHEN** a stable or release-candidate build targets a development Ledger, even with a matching build digest in the approval
- **THEN** startup and explicit migration refuse before writing and direct the Operator to a separate empty database

#### Scenario: Reject a mismatched reuse approval

- **WHEN** the approval is missing or names a different database, contents, or build
- **THEN** startup and explicit migration refuse it before writing
- **AND** for a mismatched approval the next action uses read-only inspection with the same configuration
