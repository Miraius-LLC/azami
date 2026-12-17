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

Team selectors SHALL accept an exact active name or an immutable Team ID
through `--team` and any equivalent positional selector. Irreversible
Team writes require an explicit immutable ID. Omission SHALL preserve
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

Rename SHALL require an explicit immutable Team ID, `--name` and `--command-id`.
Only the current coordinator of the Team or its owning Operator SHALL rename
an active Team. The server SHALL record the previous name if present, the
new name and the authenticated actor with the Team ID and Command ID.
The event, active name reservation and
command receipt SHALL commit together. The Team's Formation, seats, Tasks and
Delivery records SHALL retain their identities and history.

#### Scenario: Rename active work

- **WHEN** an authorized caller renames an active Team to a free valid name
- **THEN** the result and subsequent status show the new name and the same Team ID
- **AND** the history records the old name, new name and actor
- **AND** the former name becomes available without a redirect

#### Scenario: Assign the first name to a pre-naming Team

- **WHEN** startup opens a compatible Ledger with an active Team created before naming
- **THEN** the Team and its Tasks remain available by their existing IDs
- **AND** an authorized rename by ID adds the first name without rewriting the Team's history

#### Scenario: Require explicit and effective rename inputs

- **WHEN** the caller omits the target, new name or Command ID, or asks for the current name in a new command
- **THEN** the CLI reports `invalid_arguments`, exit 2 and `retry_safe: false`, with a correction and `azami team rename --help`
- **AND** no rename event or command receipt is created

### Requirement: Confirm the Team ID before dispatching an irreversible Team write

A name in any target of an irreversible Team operation SHALL stop it before
a write. The CLI SHALL bind the explicitly supplied immutable Team ID to the
Command ID before dispatch. The server SHALL accept only immutable IDs for
these writes, including close, rename, abandon-input and future operations
with irreversible effects on a selected Team.

#### Scenario: Inspect an irreversible Team target by name

- **WHEN** close, rename or abandon-input specifies a name that resolves to one authorized Team
- **THEN** the CLI returns `team_target_id_required`, exit 2 and `retry_safe: false`, with the matched ID and a read-only inspection command
- **AND** it submits no write RPC and offers no write command using a freshly resolved ID

#### Scenario: Re-enter a name-based rename after an uncommitted write

- **WHEN** an ID-confirmed rename of Team A did not commit, A closed, and Team B took its name
- **AND** the caller re-enters the name-based line with the same Command ID
- **THEN** the CLI stops before sending a write and never binds that Command ID to Team B
- **AND** it explains that a retry requires the original ID, and directs the caller to inspect original records if it is unknown

#### Scenario: Re-enter a name-based close after an uncommitted write

- **WHEN** closing Team A by its ID did not commit, A was renamed, and Team B took its former name
- **AND** the caller re-enters a close using that name and the original Command ID
- **THEN** the CLI submits no close RPC and suggests inspection only
- **AND** retrying with the original Team ID and Command ID applies the existing close checks to A alone, leaving B active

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
- **AND** guidance asks the owning Operator to inspect `azami team show --operator --team ORIGINAL_ID` in their own terminal
- **AND** the CLI does not switch credentials or replay under another seat or the Operator

#### Scenario: Refuse a replay after moving away and back

- **WHEN** the same Member returns to the coordinator Role after a committed rename under an earlier placement
- **THEN** the server compares the recorded placement Event ID to the current placement Event ID and refuses the replay despite matching Member and Role
- **AND** the refusal uses lost-seat guidance without writing or returning the recorded result
- **AND** a renewed credential for the same live placement can replay the original result under normal authorization

#### Scenario: Inspect an uncertain outcome using the original authority

- **WHEN** a rename returns an uncertain outcome
- **THEN** the diagnostic includes the pinned Team ID and original Command ID, and suggests `azami team show --team ORIGINAL_ID` with `--operator` if originally used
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
