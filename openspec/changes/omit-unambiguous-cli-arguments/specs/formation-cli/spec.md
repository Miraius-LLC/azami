## ADDED Requirements

### Requirement: Infer an omitted CLI target from verified context

Azami SHALL infer an omitted Team, Task recipient, or vacant Role only when the relevant verified context supplies one eligible candidate. Recovery of an earlier write SHALL reuse its original recorded identity.

#### Scenario: Create a Task without a recipient

- **WHEN** the verified coordinator supplies a summary and exactly one other Member is seated
- **THEN** the Task is created for that Member. The coordinator can assign a Task to their own seat by naming it explicitly

#### Scenario: More than one candidate exists

- **WHEN** the omitted target has several eligible candidates
- **THEN** Azami rejects the operation without writing a change

#### Scenario: Read a recorded Message in a single seat

- **WHEN** the original sender provides the Command ID and standard input carries no body
- **THEN** the verified seat supplies the Team for the read-only lookup

#### Scenario: Print a same-Team Message reply command

- **WHEN** a received Message includes a reply command for a sender in the same Team
- **THEN** the command omits `--team` regardless of the read arguments or delivery reference
- **AND** cross-Team reply guidance keeps the explicit Team
