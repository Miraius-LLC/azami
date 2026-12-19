## ADDED Requirements

### Requirement: Preserve managed Worker replacement when retiring older children

Managed replacement SHALL use child v3 after retirement of child v1 and
v2. The host SHALL preserve its control contract and stored receipt
evidence. Unsupported child negotiation SHALL fail before starting an
incompatible delivery connection.

#### Scenario: A supported host replaces its child

- **WHEN** the owned host negotiates v3 with a supported replacement build
- **THEN** replacement retains the receipt listener and existing restart workflow
- **AND** pending ordinary and late Receipts can finish via the supported child

#### Scenario: A selected image offers only an older child protocol

- **WHEN** the host verifies that the selected image cannot negotiate v3
- **THEN** the host leaves the running child and durable state unchanged
- **AND** it reports the incompatible replacement

### Requirement: Diagnose old Worker service registrations

The installer and service inspection SHALL preserve an unowned or
unsupported launcher definition and give the applicable next action.
The current launchd and systemd definitions SHALL keep their explicit
settings and the ordinary restart and status behavior.

#### Scenario: A retired service definition is registered

- **WHEN** current installation encounters a definition that requires the originating build for safe removal
- **THEN** it reports the repair using that build and leaves the existing registration intact

#### Scenario: Current service installation is repeated

- **WHEN** the current owned definition and desired settings already match
- **THEN** rerunning installation preserves the definition and service behavior
