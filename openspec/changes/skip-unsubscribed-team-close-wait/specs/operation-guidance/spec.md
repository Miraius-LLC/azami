## ADDED Requirements

### Requirement: Preserve the original Command ID after an unconfirmed Team close

After an unconfirmed Team close, the CLI SHALL offer Team inspection and
provide the exact repeat command with the original Team, Command ID and
authority. The failure SHALL remain unsafe for automatic retry. Repeating a
recorded close with the same authorized request SHALL return its original
result without creating another close.

#### Scenario: The Coordinator loses the response after Close

- **WHEN** a Team close from the Coordinator's seat commits but its response is lost
- **THEN** the CLI offers Team inspection and an exact repeat using the original Command ID from the same seat
- **AND** the repeat confirms the recorded close without recording another Close

#### Scenario: The Operator loses the response

- **WHEN** an explicit Operator close returns an unconfirmed outcome
- **THEN** both suggested commands retain explicit Operator authority
