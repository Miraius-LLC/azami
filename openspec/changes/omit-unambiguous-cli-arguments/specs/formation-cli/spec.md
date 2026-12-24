## ADDED Requirements

### Requirement: Infer an omitted CLI target from verified context

Azami SHALL infer an omitted Team, Task recipient, or vacant Role only when the relevant verified context supplies one eligible candidate. Recovery of an earlier write SHALL reuse its original recorded identity.

#### Scenario: Create a Task without a recipient

- **WHEN** the verified coordinator supplies a summary and exactly one eligible recipient exists
- **THEN** the Task is created for that recipient

#### Scenario: More than one candidate exists

- **WHEN** the omitted target has several eligible candidates
- **THEN** Azami rejects the operation without writing a change

#### Scenario: Read a recorded Message in a single seat

- **WHEN** the original sender provides the Command ID and standard input carries no body
- **THEN** the verified seat supplies the Team for the read-only lookup

#### Scenario: Recover a coordinator on a registered Node

- **WHEN** the calling Node's directory has one Team with the specified coordinator
- **THEN** Azami uses that Team's immutable ID for the existing recovery path
