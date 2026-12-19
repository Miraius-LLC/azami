## ADDED Requirements

### Requirement: Save enrolled credentials according to scope

The receiving device SHALL commit the approved Client credential to the
existing origin-scoped Operator store or the Worker credential to the
existing protected Worker store. Both interactive and non-interactive
Operator commands SHALL select the saved Client for the effective origin.
Combined setup
SHALL be offered only when both stores are owned by the same local OS
account. Separate stores SHALL NOT be described as an OS isolation boundary.

#### Scenario: Keychain access prevents an Operator save

- **WHEN** the OS keyring write cannot be confirmed and the existing safe protected-file fallback does not apply
- **THEN** the CLI reports a storage failure and the Server does not activate the new Client credential

#### Scenario: A Worker reconnects without a terminal

- **WHEN** an approved Worker has committed its Worker credential and starts as a service
- **THEN** it can reconnect using the protected Worker credential for its enrolled origin without an Operator token or terminal
