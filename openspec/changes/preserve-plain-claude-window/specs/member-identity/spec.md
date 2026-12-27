## ADDED Requirements

### Requirement: Pending ordinary-terminal Claude window continuity

An incomplete observation SHALL keep a previously observed Claude window
pending while the same terminal and process can be independently verified.
The pending window SHALL have no confirmed session or authority for Delivery
or Member credentials.

#### Scenario: One observation is incomplete

- **WHEN** the Worker cannot confirm the conversation but can still verify the same terminal and process
- **THEN** the same window remains visible without a confirmed session
- **AND** Delivery and Member credentials require fresh verification

#### Scenario: The previous identity is disproved

- **WHEN** the terminal or process ends or a different conversation is observed
- **THEN** the Worker withdraws the previous conversation observation
