# operator-credential Specification

## Purpose

Remove a saved local Operator credential for the selected Server origin without exposing the credential.

## Requirements

### Requirement: Forget the local Operator credential by origin

The CLI SHALL expose a local forget operation for the effective Operator
origin. Code enrollment SHALL be the entry point for acquiring saved
Operator credentials. Outputs SHALL omit credential values.

#### Scenario: Forget the saved credential

- **WHEN** the Operator runs `azami operator forget`
- **THEN** the CLI attempts both stores independently and reports for each whether removal is confirmed
- **AND** an unknown protected file location is unconfirmed
- **AND** it leaves other origins, Worker credentials, and server-side credentials unchanged

#### Scenario: Invalid origin

- **WHEN** the configured origin is invalid
- **THEN** the CLI reports the failure without changing saved credentials
