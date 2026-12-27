## ADDED Requirements

### Requirement: Verify caller continuity through Formation entry

Azami SHALL identify a seated caller by the verified conversation and its Ledger placement. A seating change SHALL confirm at execution that the caller's window, launch, conversation, and Worker generation match the evidence from Prepare. Delivery capability changes SHALL NOT invalidate the caller's identity. Recoverable Message and Task operations SHALL allow the same caller and placement to complete across a Worker reconnect.

#### Scenario: Only the caller's Message delivery capability changes

- **WHEN** an authorized Member prepares a seating change and only the caller's delivery capability changes before execution
- **THEN** the seating change executes under the same caller and placement

#### Scenario: The caller returns to the same conversation after a Worker reconnect

- **WHEN** the Worker reconnects between Prepare and Execute for a recoverable Message or Task operation and the caller returns to the same conversation
- **THEN** the operation can complete with the original placement and authority

#### Scenario: The window now hosts a different conversation

- **WHEN** a current observation identifies a different conversation in the caller's window before execution
- **THEN** the prepared authority cannot be used to execute the operation
