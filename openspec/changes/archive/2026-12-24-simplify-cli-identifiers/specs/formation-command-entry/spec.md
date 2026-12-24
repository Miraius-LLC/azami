## MODIFIED Requirements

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

- **WHEN** Task creation cannot establish its outcome
- **THEN** the CLI offers a read-only lookup with the original Command ID and without creation inputs
- **AND** an unknown outcome remains unknown and retry safety remains false

#### Scenario: Look up a Task by its original Command ID

- **WHEN** the original authorized caller runs Task create with a Command ID and no creation inputs
- **THEN** Azami returns the recorded Task for that Command ID if it can verify the caller and scope
- **AND** the lookup never creates a Task or reoffers a Delivery
- **AND** a supplied Team selector narrows the lookup and does not change it into a write

#### Scenario: Repeat the complete Task creation inputs

- **WHEN** an authorized caller supplies the recipient, summary and acceptance criteria with a Command ID
- **THEN** Azami uses the same write path whether the Team is explicit or resolved from the caller's seat
- **AND** a repeated write requires the original actor and intent to return the original Task
- **AND** supplying only part of the creation inputs fails before any write

#### Scenario: Inspect Task create help

- **WHEN** a caller requests `azami task create --help`
- **THEN** the Command ID option explains the read-only form without creation inputs
