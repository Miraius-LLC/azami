## MODIFIED Requirements

### Requirement: Confirm the Team ID before dispatching an irreversible Team write

Team close and rename SHALL accept a name, an eight-character reference, or the
immutable Team ID for a new write. The CLI and Server SHALL use the existing
authorized Team selection and bind the selected immutable ID before dispatch.
Team close SHALL require an explicit target. A successful close SHALL identify
the Team by name and short reference where available.

#### Scenario: Inspect an irreversible Team target by name

- **WHEN** close or rename specifies a name or eight-character reference matching one authorized Team
- **THEN** the operation uses that Team without asking for another identifier
- **AND** no write is submitted if the selector has no match or is ambiguous

#### Scenario: Re-enter a name-based rename after an uncommitted write

- **WHEN** an ID-confirmed rename of Team A did not commit, A closed, and Team B took its name
- **AND** the caller re-enters the name-based line with the same Command ID
- **THEN** the CLI stops before sending a write and never binds that Command ID to Team B
- **AND** recovery uses the original Team ID

#### Scenario: Re-enter a name-based close after an uncommitted write

- **WHEN** closing Team A by its ID did not commit, A was renamed, and Team B took its former name
- **AND** the caller re-enters a close using that name and the original Command ID
- **THEN** the request only looks up the recorded closure and does not close Team B
- **AND** retrying with the original Team ID and Command ID applies the existing close checks to A alone
