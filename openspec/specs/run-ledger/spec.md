# run-ledger Specification

## Purpose

Persist ordered lifecycle events so Run and Assignment state can be rebuilt
after a server restart.

## Requirements

### Requirement: Persist ordered lifecycle events

The SQLite and PostgreSQL adapters SHALL append each lifecycle event with
the ADR 0004 envelope, a unique event identifier, and an adapter-assigned
global sequence. Each adapter SHALL read a Run's events in ascending
sequence order. Sequence gaps are allowed.

#### Scenario: Read interleaved Runs

- **WHEN** events for multiple Runs are appended to the same ledger
- **THEN** reading one Run returns only its events in the original append order
- **AND** the events retain their global sequence numbers and envelope facts

### Requirement: Preserve the schema version 1 payload

The ledger SHALL use the frozen version 1 JSON representation for version
1 transitions. Renaming domain types, variants, or fields SHALL preserve
the ability to read existing version 1 payloads and write the same bytes
for equivalent transitions.

#### Scenario: Read and write version 1 after a domain rename

- **WHEN** a version 1 payload is read after the corresponding domain type is renamed
- **THEN** it decodes to the same lifecycle facts
- **AND** writing those facts produces the original version 1 JSON bytes

### Requirement: Rebuild current lifecycle state

Lifecycle replay SHALL use the domain transition rules to rebuild a Run and
its Assignments. An event with an unsupported schema version SHALL fail
reading so replay cannot silently omit state changes.

#### Scenario: Reject contradictory Member provenance

- **WHEN** an event with an explicit acting Member is read for replay and its envelope attributes the action to a different Member
- **THEN** the ledger reader rejects the event as invalid without substituting either identity

#### Scenario: Restart after handing over an Assignment

- **WHEN** the adapter reopens a SQLite file containing a Run with an
  Assignment handover and subsequent activity
- **THEN** replay reconstructs the same Run, assignee, acknowledgments,
  report metadata, and closure as the live projection

### Requirement: Make lifecycle commands safe to retry

Both adapters SHALL validate the ordered events for a command against
lifecycle replay and commit the events and their recorded sequence range in
one transaction. A command ID identifies one intent across the deployment.
Intent includes the Run, the ordered transitions, and the member and role
of each actor. Event IDs, timestamps, sessions, Nodes, and causation IDs
record the original delivery and MAY differ on a retry.

#### Scenario: Retry a committed command

- **WHEN** a command is submitted again with the same intent, including when
  the retry supplies different event IDs or follows later lifecycle changes
- **THEN** the adapter returns the original event sequences and the Run state
  reconstructed through the last event of that command
- **AND** replay decodes the original events using their stored schema version
- **AND** the ledger remains unchanged

#### Scenario: Reuse a command ID for different work

- **WHEN** a retry changes the Run, actor, or ordered transitions for an
  existing command ID
- **THEN** the adapter returns `ledger_command_conflict` and writes nothing

#### Scenario: Fail to commit a multi-event command

- **WHEN** validation or persistence fails for any event in a command
- **THEN** neither the command result nor any event from that attempt is committed

#### Scenario: Retry a command stored before batch results

- **WHEN** the ledger contains exactly one older event with the command ID
- **THEN** a matching retry returns its sequence and the Run state through that event

#### Scenario: Reject an ambiguous legacy command ID

- **WHEN** the command ID appears on multiple older events without a recorded batch boundary
- **THEN** the adapter returns `ledger_command_conflict` and writes nothing

### Requirement: Reject credentials at the ledger write boundary

The ledger SHALL check all caller-supplied text in the stored event envelope
and payload before writing. It SHALL reject recognized credentials with
`ledger_contains_secret` and omit the submitted text from the error. CLI and
MCP writes SHALL use this same boundary. A rejection SHALL leave the entire
command unwritten.

#### Scenario: Submit an event with a credential

- **WHEN** a new event includes a recognized credential, including in an
  Assignment summary or acceptance condition or in a Run's Formation defaults
- **THEN** the ledger rejects the write and records neither events nor a command result from the attempt

#### Scenario: Read earlier events

- **WHEN** a stored event contains text that matches the current detection rules
- **THEN** the ledger reads and replays the stored event without applying the write rule

### Requirement: Recognize the Ledger before startup changes

For the pre-v0.0.3 migration chain, the policies below govern startup
and explicit migration. The v0.0.3 baseline has its own admission rules.

Server startup and explicit migration SHALL initialize an empty destination or
verify an existing Ledger's migration versions and checksums under the
migration lock. The Server SHALL refuse unrecognized, mismatched, or newer
histories before applying migrations. SQLite MAY perform normal journal
recovery.

#### Scenario: Initialize or resume a Team

- **WHEN** the destination is empty or its Ledger history matches this build
- **THEN** the Server initializes it or opens it under the ordinary migration policy
- **AND** an existing compatible Team can continue without Operator intervention

#### Scenario: Refuse an unsuitable destination

- **WHEN** a destination contains unrecognized data or its Ledger history is mismatched or newer
- **THEN** the Server refuses before applying migrations
- **AND** the diagnostic distinguishes the reason and gives case-specific recovery guidance

#### Scenario: Startup runs out of time waiting for a migration

- **WHEN** startup cannot acquire a required lock within the budget
- **THEN** the Server reports `ledger_migration_timeout` with exit status 1 and stays unready
- **AND** the diagnostic explains the time budget and advises retrying with the original settings after any competing operations finish
- **AND** the JSON cause is `startup_deadline_exceeded`
- **AND** the original command is offered as retry-safe when it can be represented safely

#### Scenario: A permitted migration plan exceeds the remaining startup time

- **WHEN** the upper time bound of an otherwise permitted pre-baseline PostgreSQL or existing SQLite migration plan exceeds the remaining startup time
- **THEN** the Server reports `ledger_migration_timeout` with exit status 1 and stays unready
- **AND** the diagnostic identifies the plan's time bound and reports the JSON cause `startup_budget_insufficient`
- **AND** the original startup command is offered as retry-safe when it can be represented safely

#### Scenario: Initialize a fresh SQLite Ledger within the startup deadline

- **WHEN** SQLite startup on the pre-baseline chain finds no migration history, compatibility metadata, or other user schema object in the transaction opened by `BEGIN IMMEDIATE`
- **THEN** it skips the combined plan estimate and uses the same deadline for the lock, inspection, and SQL
- **AND** migration policy, transaction support, history checksums, and compatibility generation remain checked
- **AND** if the deadline expires before commit begins, startup awaits rollback and remains unready
- **AND** once commit or rollback starts, startup awaits its result outside the deadline
- **AND** PostgreSQL, existing Ledgers, and explicit migrations retain their existing admission rules
