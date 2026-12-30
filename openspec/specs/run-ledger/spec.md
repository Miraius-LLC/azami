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

Both adapters SHALL validate ordered Events against lifecycle replay.
On a baseline Ledger, keyed writers SHALL commit Events and their result
range in the same transaction. A Command ID identifies one intent across
the deployment, including the Team, ordered transitions, and actor's
Member and Role. Event IDs, timestamps, sessions, Nodes, and causation IDs
record the original delivery and MAY differ on retry.

#### Scenario: Retry a committed command

- **WHEN** the original actor retries the same intent, including after later lifecycle changes or with different Event IDs
- **THEN** the adapter returns the original outcome and Command range, including Team state through the last recorded Event
- **AND** replay decodes the original Events using their stored version
- **AND** it creates no duplicate Task or Report
- **AND** an eligible Task reoffer follows the existing admission and observation requirements independently of the recorded command result

#### Scenario: Reuse a command ID for different work

- **WHEN** the retry changes the Team, actor, or ordered transitions for an existing Command ID
- **THEN** the adapter returns `ledger_command_conflict` and writes nothing

#### Scenario: Fail to commit a multi-event command

- **WHEN** validation or persistence fails for any Event in a command
- **THEN** neither the range nor any Event from the attempt commits

#### Scenario: Refuse a recorded baseline Command ID without a range

- **WHEN** a v0.0.3 baseline Ledger records a Command ID on Events but lacks its result range
- **THEN** the adapter refuses the retry without adding an Event or treating the ID as unused

#### Scenario: Retry a command stored before batch results

- **WHEN** a pre-baseline Ledger handled by its matching build contains exactly one older Event with the Command ID
- **THEN** a matching retry returns its sequence and the Team state through that Event

#### Scenario: Reject an ambiguous legacy command ID

- **WHEN** a pre-baseline Command ID appears on multiple older Events without a batch boundary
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

### Requirement: Recognize the v0.0.3 Ledger baseline before writing

At the v0.0.3 cutover, startup and explicit migration SHALL classify the
effective destination under its migration lock before any schema, data,
or history changes. They SHALL initialize an empty destination, reopen a
matching baseline, or refuse it. A matching Ledger SHALL contain every
object in the backend's required baseline schema, including objects
first used by runtime operations, and satisfy the seed checks.

#### Scenario: Initialize an empty Ledger

- **WHEN** the locked destination has no migration history, prior Ledger metadata, or user schema objects
- **THEN** the Server creates the baseline schema and required initial rows
- **AND** it records exactly one successful migration with the backend's baseline number and checksum in the same transaction
- **AND** concurrent initialization cannot apply the baseline twice

#### Scenario: Reopen the matching baseline

- **WHEN** history contains exactly the successful baseline record with the expected number and checksum and the required schema is present
- **THEN** startup opens the Ledger and explicit migration verifies it without reapplying the baseline
- **AND** the check covers required objects and migration history. Extra objects added manually to a matching Ledger are outside the check.
- **AND** recorded Teams, Tasks, Messages, and results remain available

#### Scenario: Refuse a previous or incomplete database

- **WHEN** the destination has an old history, unrelated objects, an incomplete baseline, or an invalid or mismatched checksum
- **THEN** both entry points refuse before modifying schema, rows, or history
- **AND** the diagnostic for a previous Ledger directs the operator to its previous build for access and a separate empty destination for initialization
- **AND** SQLite may perform normal journal recovery

#### Scenario: Refuse a matching history with damaged structure or seeds

- **WHEN** the baseline history matches but a required relation, column, key, index, or constraint is missing or invalid
- **THEN** startup and explicit migration refuse without changing schema, rows, history, or sequence state
- **AND** both verify baseline runtime tables including `azami_report_content`, the Ledger Event and command-result tables, Event sequence allocation, and the Team name projection table and enabled triggers
- **AND** PostgreSQL verifies that the Event trigger invokes the expected function in the fixed schema and that the function's Ledger references stay there
- **AND** both verify the enrollment control singleton with key `1` and the global Message usage row with key `('', '')`, including their fixed keys and valid constraints
- **AND** legitimate changes to enrollment state or allocated Message bytes satisfy the seed checks

### Requirement: Keep PostgreSQL operations in the selected Ledger schema

The Server SHALL select one PostgreSQL database and schema from its
effective deployment connection settings. Every migration, runtime pool
connection, reconnection, and Ledger trigger SHALL use that target.
An explicitly selected target that is absent, inaccessible, or ambiguous
SHALL fail closed without falling back to a later schema.

#### Scenario: Select the role schema on the PostgreSQL default path

- **WHEN** PostgreSQL applies its built-in `"$user", public` path and the connected role has a usable same-named schema containing a previous Ledger
- **THEN** startup and explicit migration classify that schema and refuse the previous Ledger
- **AND** an empty `public` and the role schema both remain unchanged

#### Scenario: Reject a missing explicitly selected schema

- **WHEN** the selected schema is absent or invisible and a later search-path entry contains a valid Ledger
- **THEN** startup and explicit migration refuse the configured destination without using the later Ledger
- **AND** both schemas retain their schema objects, rows, history, and sequence state

#### Scenario: Ignore temporary and secondary history shadows

- **WHEN** a temporary schema and a secondary schema contain migration history tables with the same name as the selected Ledger history
- **THEN** the locked classification uses only the selected schema's objects and history
- **AND** a selected schema with Ledger objects but missing its own history is refused
- **AND** neither shadow influences classification or receives Ledger changes

#### Scenario: Use the same schema on a new runtime connection

- **WHEN** a runtime pool creates or reconnects a connection after the successful startup check
- **THEN** Task writes and Team name reservation and release use the original fixed target
- **AND** an unverified connection cannot execute a Ledger operation
- **AND** schema objects, rows, history, and sequence state in any secondary schema remain unchanged

### Requirement: Bound startup while initializing the baseline

Startup SHALL share its existing absolute deadline across connection,
lock acquisition, inspection, and baseline SQL. SQLite SHALL use the
remaining time for fresh initialization. PostgreSQL SHALL retain its
startup estimate check for the baseline. Explicit migration uses the
same destination checks without the startup deadline.

#### Scenario: Initialization fits after a lock wait

- **WHEN** the lock becomes available with sufficient time left under the backend's startup policy
- **THEN** the Server can commit the complete baseline and become ready

#### Scenario: Startup reaches its deadline

- **WHEN** startup exhausts its deadline acquiring the lock or running baseline SQL
- **THEN** the Server reports `ledger_migration_timeout` and stays unready
- **AND** if a transaction is open and commit has not begun, it awaits rollback and leaves no partial baseline
- **AND** once commit or rollback starts, the Server waits for its result outside the startup deadline

#### Scenario: Reconcile a lost initialization commit result

- **WHEN** the result of initialization COMMIT is unknown
- **THEN** the Server checks the same destination on a fresh connection under the migration lock
- **AND** a complete committed baseline is verified and reopened, an empty destination may be initialized within the applicable budget, and any other state is refused

#### Scenario: The PostgreSQL estimate exceeds the remaining time

- **WHEN** the otherwise permitted PostgreSQL baseline exceeds the existing startup estimate check
- **THEN** the Server reports `ledger_migration_timeout` with cause `startup_budget_insufficient` and stays unready
- **AND** it leaves the destination unchanged

### Requirement: Diagnose slow Ledger writer transactions

The Server SHALL use the same one-second diagnostic threshold for SQLite and PostgreSQL writer acquisition and hold. Each qualifying interval SHALL be offered as a single structured log record with the entry name, phase, elapsed milliseconds, observation time, and known outcome. The logging path SHALL avoid waiting for output or queue capacity and SHALL leave database results independent of log delivery. The record SHALL exclude bodies, Team names, credentials, and connection details.

#### Scenario: Slow acquisition and short completed hold

- **WHEN** a writer waits at least one second to acquire the database writer and then holds it for less than one second
- **THEN** the Server offers one acquisition record and emits no hold record

#### Scenario: Slow hold after immediate acquisition

- **WHEN** the writer acquires promptly, holds the writer at least one second and receives COMMIT or ROLLBACK acknowledgement
- **THEN** the Server offers a hold record identifying the acknowledged outcome

#### Scenario: Hold canceled before an acknowledged end

- **WHEN** a writer is canceled after observing at least one second of hold without an acknowledged end
- **THEN** the Server offers a hold record identifying the elapsed time as a lower bound and the outcome as unconfirmed

#### Scenario: Logging is unavailable

- **WHEN** the diagnostic cannot be queued or output
- **THEN** Ledger acquisition and completion proceed without waiting on logging

### Requirement: File-backed SQLite permits writes during Ledger reads

The Server SHALL use private-cache SQLite connections and write-ahead
logging for an admitted file-backed runtime Ledger. It SHALL enable WAL
after Ledger admission and before readiness within the startup deadline.
An admission rejection SHALL leave the database journal mode unchanged.

#### Scenario: A reader keeps a snapshot while a Task is cancelled

- **WHEN** one connection holds a read snapshot of the file-backed Ledger
- **THEN** another connection can commit a Task cancellation while the reader remains open
- **AND** the reader continues to see its original snapshot
- **AND** a new read sees the committed cancellation

### Requirement: Preserve current records and their write gates

The v0.0.3 Server SHALL replay current records from its supported fresh
Ledger baseline and SHALL NOT write retired row forms. It MAY decode them.
Reader admission for a supported activation pair SHALL be independent of
decoding retired Event rows. Fenced offers and current deferrals SHALL
retain Event Registry and Reader lease checks. Input permission SHALL
follow committed evidence. A missing gate SHALL NOT enable an older
write form or a weaker admission check.

#### Scenario: A supported Ledger is reopened by a declared replacement

- **WHEN** startup opens a Ledger whose current record formats and activation evidence the replacement supports
- **THEN** the Server SHALL preserve Team history, placements, Reports, Delivery and Receipt correlation, and recorded Command results
- **AND** old evidence SHALL NOT permit duplicate input

#### Scenario: A supplied seating intent is unsupported

- **WHEN** a plan supplies an obsolete or mismatched seating intent
- **THEN** the Server SHALL reject it before changing placements or appending Events
- **AND** the current ordinary plan and separate Role-add intent retain their own scopes
