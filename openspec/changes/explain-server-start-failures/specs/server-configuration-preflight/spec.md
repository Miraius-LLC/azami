# server-configuration-preflight Specification

## ADDED Requirements

### Requirement: Identify the configuration file that stopped the Server

When a Server command cannot use a configuration file, the CLI and the
structured Server log SHALL report `server_configuration_invalid`, exit with
status 78, and mark the operation as unsafe to retry. The report SHALL name
the file. The next command SHALL be `azami server show config` with the
selected deployment file and listener overrides.

#### Scenario: The deployment file is missing

- **WHEN** `--config` or `AZAMI_CONFIG` selects a file that does not exist
- **THEN** the Server exits before opening its listeners or the Ledger
- **AND** the report names the missing file and both ways of selecting it

### Requirement: Locate rejected configuration without exposing values

For rejected content, the report SHALL give the line and, when the TOML
parses and the key is a bare TOML key, the dotted setting name. The report
and the Server log SHALL NOT contain setting values, quoted keys, or other
file text.

#### Scenario: A setting is misspelled

- **WHEN** a configuration file contains an unknown setting or a value of the wrong type
- **THEN** the report names the file, the line, and the setting without its value

#### Scenario: A connection URL breaks the TOML syntax

- **WHEN** an unquoted connection URL makes the file invalid TOML
- **THEN** the report names the file and line
- **AND** neither the terminal, the JSON diagnostic, nor the Server log contains any part of the URL
