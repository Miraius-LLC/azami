## ADDED Requirements

### Requirement: Stable invocation failure classification

A failure report SHALL use the code, process status, and retry safety for its
failure kind. Exit status 0 is reserved for successful outcomes.

| Failure kind | Code | Exit status | Retry safe |
| --- | --- | ---: | --- |
| Invalid arguments | `invalid_arguments` | 2 | No |
| Server command failed | `server_failed` | 1 | No |
| Readiness probe failed | `readiness_check_failed` | 4 | Yes |
| Server still starting | `readiness_starting` | 16 | Yes |

#### Scenario: Classify a failed server startup

- **WHEN** the server command fails during startup without a more specific classification
- **THEN** the executable reports `server_failed` and exits with status 1

#### Scenario: Preserve server operational logs

- **WHEN** server startup rejects conflicting API and health ports
- **THEN** the CLI reports `server_failed` on standard error
- **AND** the server log on standard output retains its `port_conflict` code

#### Scenario: Retry an unsuccessful readiness probe

- **WHEN** the server settings load successfully but the readiness probe fails without a starting response
- **THEN** the executable reports `readiness_check_failed` as retry-safe and exits with status 4

#### Scenario: Retry a readiness check while the server starts

- **WHEN** the readiness probe receives HTTP 503 with `azami-readiness: starting`
- **THEN** the executable reports `readiness_starting` as retry-safe and exits with status 16
- **AND** the next command repeats `azami server check-ready` and includes the effective deployment file as `--config` when supplied by flag or `AZAMI_CONFIG`

#### Scenario: Reject combined migration and readiness actions

- **WHEN** the invocation requests both `server migrate` and `server check-ready`
- **THEN** the executable reports `invalid_arguments` and exits with status 2 before loading server settings

#### Scenario: Direct an operator to run migrations

- **WHEN** startup requires a separate migration
- **THEN** the CLI reports `ledger_migration_required` with exit status 1 and directs the operator to back up the Ledger and run the explicit migration
- **AND** the suggested command preserves the effective deployment file as `--config` and the original listener overrides
- **AND** if `AZAMI_DATABASE_URL` supplied the Ledger URL, the command requires the original environment variable before running and the diagnostic omits its value
- **AND** if those arguments cannot be represented safely, the CLI gives migration help and tells the operator to reuse the original settings

#### Scenario: Classify a failed Ledger migration

- **WHEN** startup or explicit migration encounters a typed Ledger migration failure
- **THEN** the CLI and structured server log report the same stable migration code
- **AND** a migration timeout offers the original command after contention clears when the command can be represented safely
- **AND** other failures describe the applicable manual recovery, including complete backup restoration or selecting a compatible release, without marking the operation retry-safe

#### Scenario: Diagnose a Ledger connection failure

- **WHEN** server startup or explicit migration cannot connect to its configured Ledger
- **THEN** the executable reports `ledger_unavailable` and exits with status 1
- **AND** the JSON diagnostic includes a stable cause and the terminal diagnostic explains the cause
- **AND** connectivity, deadlines, and SQLite lock contention are retry-safe
- **AND** configuration, name resolution, TLS, authentication, missing databases, inaccessible SQLite files, and unknown causes direct the operator to inspect the effective deployment file or server environment before retrying
- **AND** the diagnostics and server log omit the connection URL and raw driver error

### Requirement: Stable Worker enrollment failure classification

Worker enrollment failures SHALL use the following stable classifications.

| Failure kind | Code | Exit status | Retry safe |
| --- | --- | ---: | --- |
| Replacement requires approval | `worker_replacement_required` | 78 | No |
| Concurrent local enrollment or recovery | `worker_enrollment_busy` | 75 | Yes |

#### Scenario: Require explicit approval to replace an enrollment

- **WHEN** join stops because the existing enrollment has not been approved for replacement
- **THEN** the CLI reports `worker_replacement_required` and offers both join and recovery help

#### Scenario: Wait for the enrollment lock

- **WHEN** a concurrent local enrollment or recovery holds the enrollment lock
- **THEN** the CLI reports `worker_enrollment_busy` and advises waiting before retrying

### Requirement: Actionable failure reports

A failure report SHALL provide a readable message and at least one next command
in addition to the classification. The executable SHALL write its terminal
failure report to standard error and exit with the reported status. Help and
version output SHALL remain successful and go to standard output. JSON
serialization SHALL represent the same classification and next commands as
the terminal report. It SHALL use the English message for that failure.

#### Scenario: Correct an invalid invocation

- **WHEN** the executable rejects its arguments
- **THEN** it writes `invalid_arguments` with a help command to standard error and exits with status 2

### Requirement: Report failures writing command results

If writing a completed command's result fails, the CLI SHALL report the
output failure on standard error and mark retry as unsafe. The command may
already have taken effect.

#### Scenario: Fail to write a command result

- **WHEN** a command completes and its result cannot be written to standard output
- **THEN** the CLI reports `output_failed` on standard error and exits with status 74
- **AND** the diagnostic marks retry as unsafe because the command may already have taken effect

#### Scenario: Check an incompatible protocol version

- **WHEN** the CLI cannot use the server protocol or a required capability
- **THEN** it suggests the available `azami --version` command and directs the operator to use the original installation channel to update the incompatible component
