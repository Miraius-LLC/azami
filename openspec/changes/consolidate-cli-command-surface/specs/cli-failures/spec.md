## MODIFIED Requirements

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

- **WHEN** the caller requests the former `server migrate` action, either alone or with a readiness action
- **THEN** the executable reports `invalid_arguments` and exits with status 2 before loading server settings

#### Scenario: Direct an operator to run migrations

- **WHEN** a supported Ledger needs schema changes before serving requests
- **THEN** the deployment guidance directs the operator to start the Server with the intended configuration and check readiness
- **AND** any required backup and compatibility checks remain part of the upgrade procedure

#### Scenario: Classify a failed Ledger migration

- **WHEN** Server startup encounters a typed Ledger migration failure
- **THEN** the CLI and structured server log report the same stable migration code
- **AND** a migration timeout offers the original startup command after contention clears when the command can be represented safely
- **AND** the command preserves the effective deployment file and original listener overrides and directs the caller to reuse any original Ledger URL environment override without exposing its value
- **AND** if the command cannot be represented safely, the CLI directs the caller to reuse the original startup settings
- **AND** other failures describe the applicable manual recovery, including complete backup restoration or selecting a compatible release, without marking the operation retry-safe

#### Scenario: Diagnose a Ledger connection failure

- **WHEN** Server startup cannot connect to its configured Ledger
- **THEN** the executable reports `ledger_unavailable` and exits with status 1
- **AND** the JSON diagnostic includes a stable cause and the terminal diagnostic explains the cause
- **AND** connectivity, deadlines, and SQLite lock contention are retry-safe
- **AND** configuration, name resolution, TLS, authentication, missing databases, inaccessible SQLite files, and unknown causes direct the operator to inspect the effective deployment file or server environment before retrying
- **AND** the diagnostics and server log omit the connection URL and raw driver error
