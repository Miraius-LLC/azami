## ADDED Requirements

### Requirement: Show when an unoffered Message is waiting for a connection

The Server SHALL distinguish a disconnected recipient in sender-facing delivery status.

#### Scenario: The recipient is disconnected before the first offer

- **WHEN** a Member sends a Message or lists sent Messages, and the recipient's Worker is disconnected before the first offer
- **THEN** the response SHALL show that delivery waits for the recipient's machine to connect
- **AND** waiting for the recipient's first conversation takes precedence over connection status

### Requirement: Wait for confirmation while reconciling a Message

While the Worker is checking the same offer without writing additional input,
the sent list and lookup SHALL show confirmation pending and the Server SHALL
withhold the unknown-outcome notification. The existing duplicate-input
prevention SHALL continue to apply.

#### Scenario: A Receipt arrives during reconciliation

- **WHEN** a Worker reports ongoing read-only reconciliation and the original Message later gets a start Receipt
- **THEN** the Message shows started and no unknown-outcome notification is created

#### Scenario: Reconciliation ends without confirmation

- **WHEN** a direct offer remains unconfirmed when the check ends or the disconnected Worker's lease lapses, including when no outcome report was received
- **THEN** the sender can see the unknown outcome and receives at most one notification

#### Scenario: A Message body expires

- **WHEN** a Message body expires without delivery evidence, including an announcement recipient whose offer never started
- **THEN** the sender receives at most one notification for that delivery

#### Scenario: A Worker reconnects within its lease

- **WHEN** a Worker reconnects before its previous lease lapses and receives a read-only reoffer
- **THEN** the sent list and lookup show confirmation pending without notifying the sender

#### Scenario: The Codex endpoint stays unavailable on a connected Worker

- **WHEN** the Codex endpoint stays unavailable throughout the delivery time budget for a read-only check
- **THEN** the Worker makes one last bounded read-only check on its existing heartbeat schedule before reporting an unconfirmed outcome once
- **AND** the Server preserves any recorded Codex queue acceptance
- **AND** confirmation from a returning endpoint or a Receipt follows the existing outcome path
