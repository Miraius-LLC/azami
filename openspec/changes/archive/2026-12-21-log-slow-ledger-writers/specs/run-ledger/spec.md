## ADDED Requirements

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
