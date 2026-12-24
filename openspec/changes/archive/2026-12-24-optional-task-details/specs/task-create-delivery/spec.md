## ADDED Requirements

### Requirement: Optional Task details

Task creation SHALL accept a summary without acceptance criteria.
Task cancellation SHALL record the cancellation with or without a reason.
Supplied details SHALL be preserved for reconciliation, delivery and
display. The recorded cancellation SHALL determine canceled status and
cancellation notice eligibility independently of the reason.

#### Scenario: Task is created without criteria

- **WHEN** the coordinator creates a Task with no criteria
- **THEN** the Task can be delivered and read with an empty list of criteria

#### Scenario: Task is canceled without a reason

- **WHEN** the coordinator cancels a Task without a reason
- **THEN** the original Command can be reconciled and the Task is shown as canceled
- **AND** its cancellation notice remains eligible without recording substitute text
