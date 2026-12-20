# formation-run-lifecycle Specification

## Purpose

Preserve Task and Delivery evidence when a verified coordinator records an unresolved input outcome.

## Requirements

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

#### Scenario: A compact hook Receipt and abandonment commit in either order

- **WHEN** the authenticated Worker submits a matching `turn_started` Receipt
  by short reference for the original admission, Bind, and native session
- **THEN** a Receipt committed first prevents later abandonment
- **AND** if abandonment committed first, the Receipt is appended as evidence,
  including after Team end, while abandonment and Team state are preserved
- **AND** replaying either recorded command with its original Command ID
  adds no Event
- **AND** recording the Receipt does not authorize another input attempt
