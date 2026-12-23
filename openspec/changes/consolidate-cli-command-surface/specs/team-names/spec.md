## MODIFIED Requirements

### Requirement: Confirm the Team ID before dispatching an irreversible Team write

A name in any target of an irreversible Team operation SHALL stop it before
a write. The CLI SHALL bind the explicitly supplied immutable Team ID to the
Command ID before dispatch. The server SHALL accept only immutable IDs for
these writes, including close, rename and future operations
with irreversible effects on a selected Team.

#### Scenario: Inspect an irreversible Team target by name

- **WHEN** close or rename specifies a name that resolves to one authorized Team
- **THEN** the CLI returns `team_target_id_required`, exit 2 and `retry_safe: false`, with the matched ID and a read-only inspection command
- **AND** it submits no write RPC and offers no write command using a freshly resolved ID

#### Scenario: Re-enter a name-based rename after an uncommitted write

- **WHEN** an ID-confirmed rename of Team A did not commit, A closed, and Team B took its name
- **AND** the caller re-enters the name-based line with the same Command ID
- **THEN** the CLI stops before sending a write and never binds that Command ID to Team B
- **AND** it explains that a retry requires the original ID, and directs the caller to inspect original records if it is unknown

#### Scenario: Re-enter a name-based close after an uncommitted write

- **WHEN** closing Team A by its ID did not commit, A was renamed, and Team B took its former name
- **AND** the caller re-enters the close using that name and the original Command ID
- **THEN** the CLI submits no close RPC and suggests inspection only
- **AND** retrying with the original Team ID and Command ID applies the existing close checks to A alone, leaving B active
