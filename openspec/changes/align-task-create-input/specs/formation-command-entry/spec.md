## ADDED Requirements

### Requirement: Resolve exact Task recipients and explain required completion criteria

Task creation SHALL use the Message Member selector syntax and SHALL require
at least one nonempty acceptance criterion for new work.

#### Scenario: Select an exact Member for a Task

- **WHEN** a coordinator creates a Task for `id=MEMBER_ID`
- **THEN** only the Member with that exact ID in the selected Team can receive the Task
- **AND** reconciliation of a recorded create resolves the selector against the original seating

#### Scenario: Omit completion criteria

- **WHEN** a caller supplies new Task inputs without `--acceptance`
- **THEN** the CLI explains in the selected language that creation requires at least one `--acceptance` and a Command ID-only lookup may omit it
- **AND** Task create help explains the same distinction
