# cli-failures Specification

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
- **THEN** the CLI reports `port_conflict` on standard error and exits with status 78
- **AND** the server log on standard output carries the same code

#### Scenario: Correct an unusable port setting

- **WHEN** a Server port setting holds something other than a port from 1 to 65535, or a listener host has no port
- **THEN** the CLI and the server log report `invalid_port`, exit with status 78, and name the setting without its value
- **AND** the next command is `azami server show config` with the original settings

#### Scenario: Retry an unsuccessful readiness probe

- **WHEN** the server settings load successfully but the readiness probe fails without a starting response
- **THEN** the executable reports `readiness_check_failed` as retry-safe and exits with status 4

#### Scenario: Retry a readiness check while the server starts

- **WHEN** the readiness probe receives HTTP 503 with `azami-readiness: starting`
- **THEN** the executable reports `readiness_starting` as retry-safe and exits with status 16
- **AND** the next command repeats `azami server show` and includes the effective deployment file as `--config` when supplied by flag or `AZAMI_CONFIG`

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

## ADDED Requirements

### Requirement: Identify the occupied Server port

When startup finds an API or health check port in use, the CLI and the
structured Server log SHALL report `listener_address_in_use`, exit with
status 1, and mark the operation as unsafe to retry. The report SHALL say
which listener needs the port and give its number.

#### Scenario: Another program holds the API port

- **WHEN** another program listens on the configured API or health check port
- **THEN** the report names that listener and port and the settings that change it
- **AND** the next command repeats startup with the original settings

#### Scenario: The same Server is already running

- **WHEN** the health check port answers readiness checks as a Server does
- **THEN** the report says that another Server is already running and gives the port
- **AND** the next command is `azami server show` with the selected deployment file

### Requirement: Distinguish refused enrollment settings

When the Ledger refuses the configured enrollment settings, startup SHALL
report `server_configuration_invalid`, exit with status 78, and mark the
operation as unsafe to retry. The report and the Server log SHALL
give a distinct cause for each correction without showing a credential or its
digest.

#### Scenario: Leave recovery mode before the reset

- **WHEN** the Server starts without `enrollment_recovery_required` while the Ledger awaits an enrollment reset
- **THEN** it exits before serving the API and reports `enrollment_reset_required`
- **AND** it explains how to complete the reset in recovery mode

#### Scenario: Change the bootstrap digest after the reset

- **WHEN** the Server first leaves recovery mode with a bootstrap digest other than the one used for the reset
- **THEN** the report gives `enrollment_reset_bootstrap_mismatch` and asks for the digest used for the reset

#### Scenario: Return to an earlier bootstrap digest

- **WHEN** the deployment file holds a bootstrap digest that an enrollment reset retired
- **THEN** the report gives `enrollment_bootstrap_reused` and names `enrollment_admin.bootstrap_sha256`

#### Scenario: The Ledger cannot be read

- **WHEN** reading or writing the enrollment registry fails for another reason
- **THEN** startup does not attribute the failure to the enrollment settings
