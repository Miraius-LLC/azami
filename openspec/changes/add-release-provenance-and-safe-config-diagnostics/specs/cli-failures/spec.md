## ADDED Requirements

### Requirement: Abbreviate home paths in shared configuration diagnostics

When a shared configuration failure identifies a file at or below the current
user's absolute home directory, the CLI SHALL display that home prefix as
`~` in terminal and JSON diagnostics. It SHALL keep the remaining path, any
available line and column, and the existing failure classification and recovery
guidance. A path outside the home directory SHALL retain its original label.

#### Scenario: Share a diagnostic about an invalid user configuration

- **WHEN** a shared configuration file below the user's home directory
  contains an invalid value
- **THEN** the terminal and JSON diagnostics identify it with a `~/` path
- **AND** both preserve the location and report `invalid_configuration`
