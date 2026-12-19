## ADDED Requirements

### Requirement: Keep Claude Member authorization current through execution

A qualified macOS stock Claude Code seat SHALL require positive evidence of the current conversation attachment. The Server SHALL compare its nonreusable attachment generation with the generation in the preparation or active read scope at the final release of protected content and at Result commit. The final decision and withdrawal of the attachment SHALL be ordered by the same Server authorization boundary.

#### Scenario: Switch conversations after preparation

- **GIVEN** a Task read or Result write was prepared for conversation A
- **WHEN** an independently established clear or resume changes the current conversation before the operation reaches its final authorization
- **THEN** Azami releases no Task content and records no Result under A's preparation
- **AND** this applies to implicit and explicit seat selection and later pages of a held read

#### Scenario: Return to the same conversation

- **GIVEN** the active conversation changes from A to B and returns to A in the same pane and PID
- **WHEN** a command presents proof prepared for the first attachment to A
- **THEN** the proof is rejected even if the UUID and socket are unchanged
- **AND** a delayed event proved to belong to the retired attachment is ignored
- **AND** an event whose origin or order is ambiguous suspends authorization until the attachment is verified again

#### Scenario: Receive no transition notification

- **GIVEN** all existing cached observations still name A and reliable current attachment evidence is unavailable
- **WHEN** an operation requests Task content or attempts to commit a Result
- **THEN** the operation is refused before releasing protected content or committing the Result
- **AND** a localized diagnostic explains the uncertainty and gives a recheck or authorized recovery step

#### Scenario: Compact the same verified attachment

- **WHEN** Claude compacts the conversation and current evidence confirms the same attachment generation and UUID
- **THEN** ordinarily authorized reads and writes continue
- **AND** the compact lifecycle event alone does not retire the generation
