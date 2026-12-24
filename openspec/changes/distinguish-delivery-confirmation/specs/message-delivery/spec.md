## ADDED Requirements

### Requirement: Wait for confirmation while reconciling a Message

While the Worker is checking the same offer without writing additional input,
the sent list and lookup SHALL show confirmation pending and the Server SHALL
withhold the unknown-outcome notification. The existing duplicate-input
prevention SHALL continue to apply.

#### Scenario: A Receipt arrives during reconciliation

- **WHEN** a Worker reports ongoing read-only reconciliation and the original Message later gets a start Receipt
- **THEN** the Message shows started and no unknown-outcome notification is created

#### Scenario: Reconciliation ends without confirmation

- **WHEN** no Receipt confirms the input and the Worker reports that reconciliation ended or the existing retention deadline is reached
- **THEN** the sender can see the unknown outcome and receives at most one notification
