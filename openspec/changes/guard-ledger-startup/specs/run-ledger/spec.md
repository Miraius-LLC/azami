## ADDED Requirements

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
