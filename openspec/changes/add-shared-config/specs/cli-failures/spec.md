## ADDED Requirements

### Requirement: Classify shared configuration failures

A command that cannot read or validate shared configuration SHALL report
`invalid_configuration`, exit with status 78, and set `retry_safe: false`.
It SHALL omit partial configuration from standard output. Invalid command
syntax SHALL retain `invalid_arguments` and status 2. Existing server
deployment failures SHALL keep their existing classification.

#### Scenario: Explain an invalid configuration in JSON

- **WHEN** the user runs `azami config explain --json` and the shared file is unreadable or invalid
- **THEN** the command writes the structured `invalid_configuration` failure to standard error and exits with status 78
- **AND** the report directs the user to correct the source and rerun the command

#### Scenario: Reject invalid command syntax first

- **WHEN** the invocation contains an unsupported flag
- **THEN** the command reports `invalid_arguments` with status 2 before shared configuration validation
