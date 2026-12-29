## ADDED Requirements

### Requirement: Notify the sender when a native socket handoff has no confirmed start

The Server SHALL preserve the original native socket handoff and notify the Message sender or Task coordinator once when the receiving process has verifiably exited and the Hook retry grace period ends without a matching start Receipt. The notice SHALL identify the original Delivery and explain how to check the original conversation before sending again. The Server SHALL NOT automatically resubmit the original input.

#### Scenario: The original process is alive or its state is unknown

- **WHEN** the receiving process remains alive, switches conversations, or cannot be checked
- **THEN** the Server does not record a notice solely because time has passed

#### Scenario: The original process verifiably exits

- **WHEN** the exact process generation that accepted the handoff has verifiably exited
- **THEN** a matching start Receipt during the Hook retry grace period prevents the notice
- **AND** if the Worker still has pending Receipts, the exit check waits up to another 60 seconds for them to drain
- **AND** without a matching start Receipt the Server preserves the handoff and records one start-unconfirmed notice
- **AND** a restart or uncertain commit response does not duplicate the notice
- **AND** a valid late Receipt still settles the original Delivery and suppresses any notice that has not been offered

#### Scenario: A different delivery route records its outcome

- **WHEN** a non-socket delivery or an owned launch records its outcome
- **THEN** this requirement does not change its outcome or trigger a notice
