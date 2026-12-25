## ADDED Requirements

### Requirement: Diagnose unversioned global TOML before fallback

Startup, explicit migration, and CLI configuration resolution SHALL
reject a present unversioned global system or user file through the
existing typed configuration failure. Its guidance SHALL identify the
layer and direct the operator to the versioned-file migration without
disclosing setting values. An absent optional file and an explicit
deployment file SHALL keep their established handling.

#### Scenario: An old global file is selected

- **WHEN** a command resolves a selected unversioned global file
- **THEN** it gives the typed migration diagnostic without opening a fallback Ledger or changing the effective origin

#### Scenario: The operator converts the old settings

- **WHEN** valid settings move into their versioned global or explicit deployment layers
- **THEN** the same values resolve under the established precedence

#### Scenario: The deployment file overrides both global database settings

- **WHEN** the explicit deployment file supplies the effective database and both old global files contain `database_url`
- **AND** the operator removes the global database keys before versioning both files
- **THEN** startup and explicit migration accept the converted files and select the same explicit database

#### Scenario: A Worker relies only on its saved origin

- **WHEN** the global files are converted and the Worker has no explicitly configured URL
- **THEN** Worker start continues to use the same saved origin
