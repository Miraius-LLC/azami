# cli-failures Specification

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
