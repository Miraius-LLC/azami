## ADDED Requirements

### Requirement: Guide callers using valid targets

The CLI SHALL point to Message write help when the destination syntax is invalid.
It SHALL recommend authorized Team inspection when a Team destination is unavailable
or changed, and suggest relaying through the caller's coordinator only when
cross-Team sending requires a coordinator.

#### Scenario: Address a displayed Team reference

- **WHEN** a coordinator sends a Message to the eight hexadecimal digits shown for an authorized Team
- **THEN** the send addresses that Team's coordinator through existing destination verification
- **AND** letter case does not change Team reference resolution

#### Scenario: Use a Command ID with a Task write

- **WHEN** a coordinator creates a Task with a Command ID and exactly one other Member is seated
- **THEN** omitting the recipient uses that Member
- **AND** a Report with a caller-supplied Command ID requires an explicit Task and explains that requirement before reading the body

#### Scenario: Close a selected Team

- **WHEN** a coordinator names a Team or supplies a short reference for a new close
- **THEN** the CLI uses the resolved immutable Team ID under the existing closure checks
- **AND** guidance for retrying an uncertain close uses the original immutable ID
