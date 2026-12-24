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

- **WHEN** no Receipt confirms the input and the check ends, the disconnected Worker fails to renew its connection before its existing lease lapses, or the existing retention deadline is reached
- **THEN** the sender can see the unknown outcome and receives at most one notification

#### Scenario: A Worker reconnects within its lease

- **WHEN** a Worker reconnects before its previous lease lapses and receives a read-only reoffer
- **THEN** the sent list and lookup show confirmation pending without notifying the sender
