## ADDED Requirements

### Requirement: Recognize the v0.0.3 Ledger baseline before writing

At the v0.0.3 cutover, startup and explicit migration SHALL classify the
effective destination under its migration lock before any schema, data,
or history changes. They SHALL initialize an empty destination, reopen a
matching baseline, or refuse it. PostgreSQL SHALL pin the effective
database and schema for inspection and writes.

#### Scenario: Initialize an empty Ledger

- **WHEN** the locked destination has no migration history, prior Ledger metadata, or user schema objects
- **THEN** the Server creates the baseline schema and required initial rows
- **AND** it records exactly one successful migration with the backend's baseline number and checksum in the same transaction
- **AND** concurrent initialization cannot apply the baseline twice

#### Scenario: Reopen the matching baseline

- **WHEN** history contains exactly the successful baseline record with the expected number and checksum and the required schema is present
- **THEN** startup opens the Ledger and explicit migration verifies it without reapplying the baseline
- **AND** recorded Teams, Tasks, Messages, and results remain available

#### Scenario: Refuse a previous or incomplete database

- **WHEN** the destination has an old history, unrelated objects, an incomplete baseline, or an invalid or mismatched checksum
- **THEN** both entry points refuse before modifying schema, rows, or history
- **AND** the diagnostic for a previous Ledger directs the operator to its previous build for access and a separate empty destination for initialization
- **AND** SQLite may perform normal journal recovery

#### Scenario: Refuse a PostgreSQL schema mismatch

- **WHEN** the intended PostgreSQL schema cannot be resolved or pinned, or the selected target is unsuitable and another schema contains matching table names
- **THEN** the Server refuses without using the other schema's history or objects
- **AND** neither schema changes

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

#### Scenario: The PostgreSQL estimate exceeds the remaining time

- **WHEN** the otherwise permitted PostgreSQL baseline exceeds the existing startup estimate check
- **THEN** the Server reports `ledger_migration_timeout` with cause `startup_budget_insufficient` and stays unready
- **AND** it leaves the destination unchanged

### Requirement: Preserve replay on the new Ledger

The new baseline SHALL preserve recorded-command recovery for the same
authorized actor and intent. A recorded Command ID with a missing result
range SHALL be refused before another mutation.

#### Scenario: Retry a recorded command after restarting

- **WHEN** the original actor retries a committed Command ID with the original intent after reopening the baseline
- **THEN** the saved outcome is returned and the Event count stays unchanged

#### Scenario: Refuse an unsafe retry

- **WHEN** a retry changes the actor or intent, or its recorded Command ID is missing the result range
- **THEN** the Server refuses and the Event count stays unchanged
