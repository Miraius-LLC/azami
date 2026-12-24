## MODIFIED Requirements

### Requirement: Resolve exact names within existing authority

Team selectors SHALL accept an exact active name, eight-character reference,
or immutable Team ID where supported by the command. Omission SHALL preserve
each command's existing defaults and explicit target requirements. Candidate
lookup SHALL use the applicable verified context and SHALL NOT grant access to
Team details or writes based on directory visibility alone.

#### Scenario: Accept opaque IDs under the existing grammar

- **WHEN** a selector uses the existing `run:` ID form and is valid under the existing ID contract
- **THEN** it selects by ID even if its bytes would be invalid in a Team name

#### Scenario: Disambiguate authorized matches

- **WHEN** an exact name matches two or more Teams after applying existing context and authorization rules
- **THEN** the command stops before acting and reports `team_name_ambiguous`, exit 5 and `retry_safe: false`
- **AND** terminal and JSON diagnostics show only the authorized candidate Team IDs and tell the caller to replace the existing positional target or `--team` value with one ID
- **AND** when both forms were supplied, guidance tells the caller to make both agree or keep only one form

#### Scenario: Conceal unavailable names

- **WHEN** a valid name has no authorized active match for the command
- **THEN** absent, ended and unauthorized matches give the same `team_name_not_found` diagnostic, exit 5 and `retry_safe: false`
- **AND** the next step is to inspect the caller's authorized directory or own seats
- **AND** permitted historical reads remain available by immutable Team ID

### Requirement: Record renames on the same Team

The current coordinator SHALL be able to rename an active
Team with `--name`. The CLI SHALL select the unique verified coordinator seat
when the target is omitted and generate a Command ID when omitted. The rename
Event, name reservation and Command receipt SHALL commit together. Existing
Formation, seat, Task and Delivery history SHALL retain its identity.

#### Scenario: Rename active work

- **WHEN** an authorized caller renames an active Team to a free valid name
- **THEN** the result and subsequent status show the new name and the same Team ID
- **AND** the history records the old name, new name and actor
- **AND** the former name becomes available without a redirect

#### Scenario: Rename without specifying the Command ID

- **WHEN** an authorized caller renames an active Team without supplying a Command ID
- **THEN** the CLI returns the generated Command ID with the recorded result
- **AND** a retry with the same Team ID, name, actor and generated Command ID returns the original result

#### Scenario: Assign the first name to a pre-naming Team

- **WHEN** startup opens a compatible Ledger with an active Team created before naming
- **THEN** the Team and its Tasks remain available by their existing IDs
- **AND** an authorized rename by ID adds the first name without rewriting the Team's history

#### Scenario: Require explicit and effective rename inputs

- **WHEN** the caller omits the new name or asks for the current name in a new command
- **THEN** the CLI reports `invalid_arguments`, exit 2 and `retry_safe: false`, with a correction and `azami team rename --help`
- **AND** no rename event or command receipt is created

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
