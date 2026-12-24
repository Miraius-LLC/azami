# message-recipient-selection Specification

## Purpose

Resolve a seated recipient by Member ID or Role without widening the caller’s authority.

## Requirements

### Requirement: Select a same-Team Message recipient by Role

The system SHALL accept an exact Member ID or exact Role ID in the existing same-Team Member recipient field. An exact current Member ID takes precedence over a Role ID. The system SHALL resolve the target only within the sender's authorized Team and keep the recipient placement fixed through submission. Selection SHALL respect the existing permission to send to the resolved Member.

#### Scenario: Send to the Coordinator Role by name

- **WHEN** a seated Member sends to the occupied Coordinator Role by its exact Role ID
- **THEN** the Message is addressed to that Role's current Member in the selected Team

#### Scenario: No eligible unique recipient

- **WHEN** a selector cannot identify an eligible current recipient, including a vacant Role or a Role in another Team
- **THEN** no body is recorded and the sender can identify the available recipients in their own Team

### Requirement: Show recipient Roles and window names

The scoped Member recipient list SHALL show each recipient's Member ID, Role ID, and a window label when the current binding can be verified. The list SHALL retain the existing Member IDs and SHALL NOT disclose another Team's seats.

#### Scenario: A window label cannot be verified

- **WHEN** a seated recipient has no verified current window label
- **THEN** the list still shows the Member ID and Role ID

### Requirement: Select a Member by Role for supported Coordinator commands

The CLI SHALL accept the same exact Member ID or unique seated Role ID in `task create` and `member show`. It SHALL select within the authorized Team and preserve the existing visibility rules and reserved selectors.

#### Scenario: A Coordinator creates a Task by Role

- **WHEN** the Coordinator uses a Role ID to create a Task for its seated Member
- **THEN** the Ledger records the resolved Member ID and delivers the Task to that Member
- **AND** replaying the same Command ID and inputs after a seating change returns the original Task

#### Scenario: A Member tries to show an unauthorized seat

- **WHEN** a Member names another seat by Role outside their authorized Member overview
- **THEN** the command does not expose that seat
