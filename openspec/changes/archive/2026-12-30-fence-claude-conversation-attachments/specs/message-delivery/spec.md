## ADDED Requirements

### Requirement: Retain and document stock Claude Delivery in v0.0.3

v0.0.3 SHALL keep the existing stock Claude Code automatic input routes and Delivery checks. The user guide SHALL describe missed or unexpectedly late input after a conversation switch and direct users to inspect Delivery before acting on it again.

#### Scenario: Delivery is outstanding during a conversation switch

- **WHEN** a user switches away from a conversation with outstanding Delivery
- **THEN** the guide explains that the input can be missed or can arrive after returning to the original conversation
- **AND** it points to existing commands to inspect the Delivery and continue outstanding Tasks without resending uncertain input
