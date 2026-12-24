## MODIFIED Requirements

### Requirement: Record renames on the same Team

Rename SHALL resolve an authorized Team and require `--name`. The CLI SHALL use or
generate a Command ID and return it. Only the coordinator or owning Operator
SHALL be allowed to rename an active Team. The former and new names, actor and Team and Command
IDs SHALL be recorded. The event, active name reservation and command receipt
SHALL commit together. Other identities and history SHALL be preserved.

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

- **WHEN** the caller omits the target or new name, or asks for the current name in a new command
- **THEN** the CLI reports `invalid_arguments`, exit 2 and `retry_safe: false`, with a correction and `azami team rename --help`
- **AND** no rename event or command receipt is created
