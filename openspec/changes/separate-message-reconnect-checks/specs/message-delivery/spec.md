## ADDED Requirements

### Requirement: Keep reconnect checks off the fresh Message input slot

Read-only reconciliation of a Message after a Worker reconnects SHALL NOT
occupy the slot that sequences current Message input for the same pane.
Pending checks SHALL still be able to settle their original attempts.

#### Scenario: A slow recheck and fresh Messages share a window

- **WHEN** the Worker is checking an earlier Message without permission to repeat its input
- **AND** fresh Messages are available for the same window
- **THEN** the Worker can start fresh input without waiting for the earlier check
- **AND** it preserves fresh input order and accepts a matching late Receipt for the original attempt
