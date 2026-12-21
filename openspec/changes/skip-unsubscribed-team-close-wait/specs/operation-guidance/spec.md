## ADDED Requirements

### Requirement: Inspect a seated Team close by its original Command ID

After an unconfirmed Team close from a verified Member seat, the CLI SHALL
offer a read-only reconciliation command scoped to the original Team,
Command ID and caller. The command SHALL return the recorded close or an
unconfirmed outcome without creating a close or requiring Operator authority.

#### Scenario: The Coordinator loses the response after Close

- **WHEN** a Team close from the Coordinator's seat commits but its response is lost
- **THEN** the suggested command confirms the recorded close using the original Command ID from the same seat

#### Scenario: No Close can be confirmed for the specified Command ID

- **WHEN** the Coordinator runs the reconciliation command and the CLI cannot confirm a recorded Close for the specified Command ID
- **THEN** the CLI returns an unconfirmed outcome
- **AND** reconciliation leaves the Team's state unchanged
