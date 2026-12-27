# team-names Specification

## Purpose

Give each Team a recognizable address in daily coordination and retain a
stable identity for its work and history when its name changes.

## Requirements

### Requirement: Create a named Team

Team creation SHALL require the positional new name in `team create NAME`.
Names SHALL contain 1–63 bytes of lowercase ASCII letters and digits in
nonempty segments separated by single hyphens. Names SHALL be unique among
active Teams of the same stored Operator on the configured server. The server
SHALL atomically reserve the name and record creation and its Command ID.

#### Scenario: Create two Teams from one Formation

- **WHEN** an authorized caller creates two Teams from the same Formation with distinct valid names
- **THEN** each result contains its requested name and immutable Team ID
- **AND** authorized `team list` and `team show` output contain the current name and ID in terminal and JSON output

#### Scenario: Create a Team from an ordinary terminal

- **WHEN** an unseated caller in an ordinary agent terminal invokes `team create example`
- **AND** the enrolled Worker's current observation confirms that terminal and conversation
- **THEN** the caller can create the Team and take its coordinator seat
- **AND** a caller whose terminal or conversation can no longer be verified is refused

#### Scenario: Refuse missing and invalid names

- **WHEN** the name is omitted, empty or outside the name grammar
- **THEN** creation fails with `invalid_arguments`, exit 2 and `retry_safe: false`
- **AND** the CLI explains the missing or invalid name and directs the caller to `azami team create --help`
- **AND** no name is generated or Team created

#### Scenario: Separate the name from the source Team

- **WHEN** a verified coordinator invokes `team create release-review --team liaison`
- **THEN** `release-review` is the proposed new name and `liaison` selects the source Team under existing source authorization
- **AND** an omitted source retains the existing own-seat rule
- **AND** Operator creation has no source Team

#### Scenario: Reserve a name within one Operator's active Teams

- **WHEN** two otherwise valid commands for different Teams under the same Operator attempt to claim the same active name, including concurrently or on different Nodes
- **THEN** at most one owns the name and any conflicting command fails atomically with `team_name_conflict`, exit 5 and `retry_safe: false`
- **AND** a Team under a different Operator may independently use the spelling
- **AND** a successful close or rename releases the former name for later use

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

### Requirement: Recover a rename by its original Team ID

After an uncertain outcome, retries SHALL use the original immutable Team
ID, Command ID, actor mode and new name.
The server SHALL verify current authority, look up the receipt, and check
active state before writing a new rename, in that order. Member receipt
replay SHALL require the original placement Event ID.

#### Scenario: Replay a committed rename after close and name reuse

- **WHEN** a rename committed, its Team closed, and another Team has taken the former name
- **AND** the same owning Operator retries with the original Team ID, Command ID and intent
- **THEN** the recorded result is returned without another rename or allocation
- **AND** reuse of that Command ID with a different authorized target or intent fails with `ledger_command_conflict` and changes neither Team

#### Scenario: Stop after an uncommitted rename and name reuse

- **WHEN** the first rename did not commit, its Team closed, and another Team has taken the original name
- **THEN** the CLI's uncertain-outcome guidance uses the original ID and does not offer a name-based retry
- **AND** an owning Operator's retry with that ID and no recorded receipt returns `team_ended` without changing either Team
- **AND** if the original ID cannot be verified, the guidance directs the caller to inspect records and leave the command unsent

#### Scenario: Refuse to retry from a lost coordinator seat

- **WHEN** the original coordinator has lost the seat or the original Team has closed
- **THEN** the Member cannot replay the receipt or write a rename using that prior authority
- **AND** guidance asks the owning Operator to inspect `azami team show --operator ORIGINAL_ID` in their own terminal
- **AND** the CLI does not switch credentials or replay under another seat or the Operator

#### Scenario: Refuse a replay after moving away and back

- **WHEN** the same Member returns to the coordinator Role after a committed rename under an earlier placement
- **THEN** the server compares the recorded placement Event ID to the current placement Event ID and refuses the replay despite matching Member and Role
- **AND** the refusal uses lost-seat guidance without writing or returning the recorded result
- **AND** a renewed credential for the same live placement can replay the original result under normal authorization

#### Scenario: Inspect an uncertain outcome using the original authority

- **WHEN** a rename returns an uncertain outcome
- **THEN** the diagnostic includes the pinned Team ID and original Command ID, and suggests `azami team show ORIGINAL_ID` with `--operator` if originally used
- **AND** the diagnostic explains that the current name alone does not establish whether that Command ID committed

### Requirement: Keep naming failure guidance scoped

Naming failures SHALL explain which operation stopped, why it stopped and an
existing next command. Terminal guidance SHALL follow the configured language
and JSON prose SHALL remain English. Output SHALL omit rejected raw input,
credential values and unauthorized names or IDs. Occupied names SHALL advise
choosing another name and offer the relevant create or rename help.

#### Scenario: Reject a name held by another active Team

- **WHEN** an otherwise authorized rename requests a name already held by another Team of the same Operator
- **THEN** the diagnostic explains that the active-name reservation failed and offers `azami team rename --help`
- **AND** the old name, Team state and command ledger are unchanged

### Requirement: Report coordinator Node names in the Team directory

Authorized Team directory pages SHALL include the registered display name of each coordinator's Node when available. The JSON output of `team list` SHALL expose that name in `coordinator_node_name`. Terminal output SHALL retain its existing columns and values.

#### Scenario: List Teams on multiple Nodes

- **WHEN** an authorized directory page includes Teams coordinated on different Nodes
- **THEN** each row includes the display name registered for its coordinator's Node
- **AND** a row whose coordinator has no registered Node display name has no name in the response
