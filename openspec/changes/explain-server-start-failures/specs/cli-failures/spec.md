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
