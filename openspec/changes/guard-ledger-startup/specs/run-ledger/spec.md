## ADDED Requirements

### Requirement: Recognize the Ledger before startup changes

Server startup and explicit migration SHALL verify the selected SQLite
file or PostgreSQL schema before persistent changes. They SHALL use the
existing migration lock and history checks. Initialization SHALL mark
only a fresh destination and publish the marker with its initial schema.

#### Scenario: Refuse an unrecognized Ledger

- **WHEN** the destination is an existing Ledger without a recognized marker
- **THEN** the Server refuses before writing Ledger or migration records
- **AND** the diagnostic identifies the refusal and directs the Operator to verify the target and select a fresh destination if intended

#### Scenario: Refuse an ambiguous or changed target

- **WHEN** a later PostgreSQL schema masks an existing Ledger or the verified file or schema changes before admission
- **THEN** the Server refuses before writing
- **AND** serving connections use the admitted schema on successful startup

#### Scenario: Restart or upgrade a recognized Ledger

- **WHEN** the Server reopens a recognized Ledger with acceptable migration history
- **THEN** it can start and apply supported migrations without approval or scanning all Ledger rows
- **AND** SQLite can recover its own hot journal during normal startup

#### Scenario: Interrupt fresh SQLite initialization

- **WHEN** initialization is interrupted before the new SQLite file is published
- **THEN** startup can retry and no existing file at the configured name is replaced
