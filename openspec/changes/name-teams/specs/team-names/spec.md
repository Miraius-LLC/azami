# Team names

## Purpose

Give each Team a recognizable address in daily coordination and retain a
stable identity for its work and history when its name changes.

## ADDED Requirements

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

Team targets SHALL accept an exact active name or an immutable Team ID through
`--team` and any equivalent positional Team selector. Omission SHALL preserve
each command's existing defaults and explicit target requirements. Candidate
lookup SHALL use the applicable verified context and SHALL NOT grant access to
Team details or writes based on directory visibility alone.

#### Scenario: Disambiguate authorized matches

- **WHEN** an exact name matches two or more Teams after applying existing context and authorization rules
- **THEN** the command stops before acting and reports `team_name_ambiguous`, exit 5 and `retry_safe: false`
- **AND** terminal and JSON diagnostics identify only the authorized candidate Team IDs and tell the caller to select one explicitly

#### Scenario: Conceal unavailable names

- **WHEN** a valid name has no authorized active match for the command
- **THEN** absent, ended and unauthorized matches give the same `team_name_not_found` diagnostic, exit 5 and `retry_safe: false`
- **AND** the next step is to inspect the caller's authorized directory or own seats
- **AND** permitted historical reads remain available by immutable Team ID

### Requirement: Record renames on the same Team

Rename SHALL require an explicit Team target, `--name` and `--command-id`.
Only the current coordinator of the Team or its owning Operator SHALL rename
an active Team. The server SHALL record the old name, new name and authenticated
actor with the Team ID and Command ID. The event, active name reservation and
command receipt SHALL commit together. The Team's Formation, seats, Tasks and
Delivery records SHALL retain their identities and history.

#### Scenario: Rename active work

- **WHEN** an authorized caller renames an active Team to a free valid name
- **THEN** the result and subsequent status show the new name and the same Team ID
- **AND** the history records the old name, new name and actor
- **AND** the former name becomes available without a redirect

#### Scenario: Require explicit and effective rename inputs

- **WHEN** the caller omits the target, new name or Command ID, or asks for the current name in a new command
- **THEN** the CLI reports `invalid_arguments`, exit 2 and `retry_safe: false`, with a correction and `azami team rename --help`
- **AND** no rename event or command receipt is created

#### Scenario: Retain the target and outcome across a retry

- **WHEN** an authorized matching retry uses the original immutable Team ID, Command ID and intent after another Team takes the old name
- **THEN** the recorded result is returned without another rename or allocation
- **AND** a conflicting target or intent fails with `ledger_command_conflict` and does not change either Team
- **AND** recovery guidance for an uncertain write carries the resolved immutable ID and original Command ID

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
