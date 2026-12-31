# message-recipient-selection Specification

## Purpose

Resolve a seated recipient by Member ID or Role without widening the caller’s authority.

## Requirements

### Requirement: Select a same-Team Message recipient by Role

The system SHALL accept a bare Member ID or Role ID, or an explicit `id=MEMBER_ID` selector, in the same-Team Member recipient field. A bare selector SHALL match an exact current Member ID before falling back to an unambiguous occupied Role ID, while an explicit exact-ID selector SHALL match only an occupied Member ID. The system SHALL resolve the target only within the sender's authorized Team, keep the recipient placement fixed through submission, and respect send permissions.

#### Scenario: Send to the Coordinator Role by name

- **WHEN** a seated Member sends to the occupied Coordinator Role by its exact Role ID
- **THEN** the Message is addressed to that Role's current Member in the selected Team

#### Scenario: An ID and a Role share a spelling

- **WHEN** the caller uses an explicit exact-ID selector
- **THEN** it resolves only an occupied Member with that exact ID, and if that Member is absent a Role of the same spelling receives no Message
- **AND** a bare selector still uses Member-ID-first resolution and unambiguous Role fallback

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

### Requirement: Explain a possible copied Member ID error

A Message write SHALL use the existing Server recipient lookup for both generated and custom Member IDs. When the Server reports the destination unavailable for an explicit `id=member-…` whose non-empty suffix is hexadecimal and is neither 64 nor 8 digits, the CLI SHALL append advice giving the supplied digit count and directing the sender to `azami member list`. The failure classification, exit status, retry safety, and JSON field structure SHALL remain unchanged.

#### Scenario: A copied generated ID is missing one digit

- **WHEN** the sender supplies an unavailable explicit Member ID with 63 hexadecimal digits after `member-`
- **THEN** the ordinary destination-unavailable diagnostic also reports the supplied length and how to check the ID

#### Scenario: A custom Member ID has 63 hexadecimal digits

- **WHEN** the same format identifies an existing authorized Member
- **THEN** the Message is recorded and can be read by that Member without an ID-format warning
