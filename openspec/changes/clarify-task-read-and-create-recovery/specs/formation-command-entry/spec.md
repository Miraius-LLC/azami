## ADDED Requirements

### Requirement: Explain missing Tasks and uncertain creation

A full Task ID that is absent from a verified coordinator's selected Team
SHALL produce Task not found using the same verified Ledger snapshot.
An unverified seat or unresolved short reference SHALL retain its existing
diagnostic and SHALL disclose no additional information about a Task.

#### Scenario: Missing full ID in the coordinator's Team

- **WHEN** a verified coordinator reads a full Task ID missing from the selected Team
- **THEN** the CLI returns `task_not_found` without indicating whether the ID exists in another Team

#### Scenario: The caller lacks authority to read the requested Task

- **WHEN** an explicit Task report read returns an actor-authorization refusal
- **THEN** the CLI preserves `team_actor_required` without disclosing whether the Task exists
- **AND** it shows a first-page command for the Task assignee or Team coordinator to run from their authorized seat

#### Scenario: Uncertain Task create without a known Team

- **WHEN** Task creation cannot establish its outcome or Team
- **THEN** the CLI offers `azami task list --all` for inspection
- **AND** the diagnostic explains matching by `command_id` in the JSON list and continuing with a returned page cursor
- **AND** the diagnostic explains that an explicit Command ID without `--team` only reconciles a prior command and creates no Task
- **AND** retry safety remains false

#### Scenario: Inspect Task create help

- **WHEN** a caller requests `azami task create --help`
- **THEN** the Command ID option explains that omitting `--team` only looks up a prior command and creates no Task
