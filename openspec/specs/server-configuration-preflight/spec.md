# server-configuration-preflight Specification

## Purpose

Let operators correct staged Server configuration before stopping the current
deployment, using the same configuration requirements as startup.

## Requirements

### Requirement: Explain remote Server configuration problems together

Server startup SHALL report independently detectable retired credential
settings and missing or invalid TLS and enrollment prerequisites together
after reading a supported TOML document. The refusal SHALL identify how to
correct each problem without exposing configuration values that contain secrets.

#### Scenario: An old deployment supplies retired credentials

- **WHEN** a non-loopback deployment supplies retired credentials and omits enrollment administration
- **THEN** one startup attempt says which retired entries to remove and which environment overrides to unset, when present
- **AND** it names `enrollment_admin.runtime_directory`, `enrollment_admin.https_origin`, and `enrollment_admin.bootstrap_sha256` and explains their required values
- **AND** it explains how to provide a private runtime mount for the release container
- **AND** it opens neither listeners nor the Ledger

#### Scenario: A staged table is incomplete

- **WHEN** the enrollment table is present but several required values are missing or invalid
- **THEN** one refusal identifies each missing or invalid value
- **AND** the refusal reveals neither hashes nor other credential values

#### Scenario: A loopback-only deployment does not use enrollment

- **WHEN** a loopback-only development deployment uses neither retired settings nor enrollment
- **THEN** configuration validation does not require an enrollment table or private runtime mount

### Requirement: Validate staged Server configuration locally

The CLI SHALL offer `azami server show config` with the startup deployment file,
environment precedence, and listener overrides. It SHALL check startup
configuration, the TLS certificate and key, and the configured enrollment
runtime directory's metadata without contacting a health listener, opening a
Ledger, binding a socket, or writing deployment files.

#### Scenario: The current Server is still running

- **WHEN** an operator checks the staged configuration with the candidate executable while the current Server runs
- **THEN** success depends on the candidate's local settings and mounted files
- **AND** success does not imply port availability, Ledger connectivity, or readiness

#### Scenario: The candidate container lacks the enrollment runtime mount

- **WHEN** the configured runtime directory is missing or is not a canonical owner-only directory for the Server UID
- **THEN** the check refuses and describes how to mount or create that directory
- **AND** it does not create directory entries or acquire the enrollment socket lock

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
