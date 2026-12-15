## ADDED Requirements

### Requirement: Admit the Ledger before startup changes

On SQLite and PostgreSQL, the server SHALL admit only an empty destination,
a Ledger already admitted for the exact server build, or a development
Ledger with verified reuse approval. Startup and explicit migration SHALL
apply the same admission check before persistent changes. A successful
initialization or approved migration SHALL record admission atomically.
Neither path SHALL clear a database or replace existing Ledger records.

#### Scenario: Initialize and restart a fresh Ledger

- **WHEN** the server starts with an independently empty database
- **THEN** it initializes the Ledger and records admission for that build
- **AND** a restart of the same build preserves its Events and command results

#### Scenario: Reject a released Ledger with a known schema

- **WHEN** the server starts or migrates an existing v0.0.2 Ledger with familiar migration metadata but no valid admission
- **THEN** it refuses the operation before any persistent change
- **AND** the Operator diagnostic identifies the admission stage, reason, and next step
- **AND** its retry safety is false and its output omits secrets and Ledger contents

#### Scenario: Refuse when the target changes during admission

- **WHEN** the inspected database or approved snapshot changes before the first persistent write
- **THEN** the server refuses the stale decision and leaves the database unchanged

### Requirement: Require evidence for development Ledger reuse

The storage admission boundary SHALL require an Operator approval backed
by verified development provenance, a restorable backup, and candidate
replay evidence for cross-build development Ledger reuse. It SHALL bind the
approval to the selected database identity, its inspected contents, and the
candidate build. It SHALL provide a read-only inspection path for gathering
this evidence. A matching schema by itself SHALL NOT confer approval.

#### Scenario: Reuse an approved development Ledger

- **WHEN** the Operator verifies the backup and candidate replay, records a reuse decision, and starts the approved build against the exact inspected Ledger
- **THEN** the server preserves recorded work and admits it for that build after normal migration and reader checks

#### Scenario: Preserve the database after read-only inspection

- **WHEN** the Operator checks a database to gather reuse evidence
- **THEN** the check returns the observed compatibility and snapshot evidence without initializing, migrating, or registering a reader

#### Scenario: Reject a mismatched reuse approval

- **WHEN** the approval is missing or names a different database, contents, or build
- **THEN** startup and explicit migration refuse it before writing
