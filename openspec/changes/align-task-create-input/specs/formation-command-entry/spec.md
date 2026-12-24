## ADDED Requirements

### Requirement: Resolve exact Task recipients

Task creation SHALL use the Message Member selector syntax.

#### Scenario: Select an exact Member for a Task

- **WHEN** a coordinator creates a Task for `id=MEMBER_ID`
- **THEN** only the Member with that exact ID in the selected Team can receive the Task
- **AND** reconciliation of a recorded create resolves the selector against the original seating
