## ADDED Requirements

### Requirement: Recover unresolved Delivery input from the coordinator seat

The current coordinator SHALL be able to record an unknown input outcome for a
Delivery in their own Team from a verified seat using
`azami team abandon-input` without `--operator`. The command SHALL require the
explicit immutable Team ID, a full Delivery ID or registered eight-character
Delivery reference, a reason, and a Command ID. The owning Operator SHALL
retain the same recovery operation through explicit Operator authority.

#### Scenario: An unresolved input lease and grace period have elapsed

- **WHEN** the current coordinator abandons unresolved admitted input after
  both deadlines expire
- **THEN** the Ledger records the coordinator, reason, and Command ID once
- **AND** the Delivery notice identifies the coordinator as the source
- **AND** a matching retry returns the same Delivery ID without recording
  another event
- **AND** the abandonment neither creates a Receipt nor permits another input attempt

#### Scenario: A caller or Delivery is outside the authorized Team

- **WHEN** a regular Member attempts abandonment, the coordinator's credential
  addresses another Team, or the Delivery reference resolves outside the selected Team
- **THEN** the command is refused without recording an event

#### Scenario: A Delivery cannot be abandoned yet

- **WHEN** the admission is already resolved or the lease and grace period have
  yet to expire
- **THEN** the command is refused without recording another outcome

#### Scenario: Unresolved input prevents a lifecycle transition

- **WHEN** the CLI reports `delivery_input_unresolved`
- **THEN** its guidance directs the coordinator to inspect Receipts and use
  `azami team abandon-input` if the outcome remains unknown after expiry
