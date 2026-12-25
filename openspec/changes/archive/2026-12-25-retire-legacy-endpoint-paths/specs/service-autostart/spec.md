## ADDED Requirements

### Requirement: Preserve managed Worker replacement when retiring older children

Live child replacement SHALL require the running host and the selected
child image to implement the same managed child protocol contract. The
host SHALL verify the selected image before sending Prepare to the
running child. An update that changes the contract SHALL restart the
managed host with a child that implements the new contract. The Worker
SHALL preserve stored Receipt evidence.

#### Scenario: The host and replacement child use the same contract

- **WHEN** the selected image passes the host's check for the current child contract
- **THEN** the existing live replacement workflow retains the same host and receipt listener
- **AND** pending ordinary and late Receipts can finish through the replacement child

#### Scenario: The selected child uses a different contract

- **WHEN** the selected image fails the host's check for the current child contract
- **THEN** the host reports the incompatible replacement before sending Prepare
- **AND** the running child and durable state are unchanged

#### Scenario: An update or rollback changes the child contract

- **WHEN** the selected build changes the managed child protocol contract
- **THEN** the service stops the running host and child and starts the host and child from the selected build
- **AND** the restarted Worker can forward pending ordinary and late Receipts

### Requirement: Diagnose old Worker service registrations

The installer and service inspection SHALL preserve an unowned or
unsupported launcher definition and give the applicable next action.
The current launchd and systemd definitions SHALL keep their explicit
settings and the ordinary restart and status behavior.

#### Scenario: A retired service definition is registered

- **WHEN** current installation encounters a definition that requires the originating build for safe removal
- **THEN** it reports the repair using that build and leaves the existing registration intact

#### Scenario: The owned registration already supports the change

- **WHEN** the owned registration supports restart as a single process or live replacement as a managed service
- **THEN** it keeps the corresponding existing update path

#### Scenario: Current service installation is repeated

- **WHEN** the current owned definition and desired settings already match
- **THEN** rerunning installation preserves the definition and service behavior
