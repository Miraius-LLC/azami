# task-create-delivery Specification

## Purpose

Define how Task creation and reconciliation report recorded work separately from Delivery evidence.

## Requirements

### Requirement: Distinguish recorded work from Delivery evidence

Task creation SHALL report the recorded Task ID separately from what the
Server could establish about Delivery. A post-commit dispatch or deferral
recording failure SHALL keep the successful creation result. The CLI SHALL
direct the caller to the Team's status to inspect Delivery.

#### Scenario: An offer is queued or deferred

- **WHEN** the Task is committed and an offer is queued to a Worker or a deferral is recorded
- **THEN** the reply identifies the Task and reports the queue or deferral outcome
- **AND** queueing is not reported as a Receipt

#### Scenario: Dispatch evidence is incomplete

- **WHEN** the Task is recorded but dispatch cannot be confirmed, or an older Server omits Delivery evidence
- **THEN** the CLI reports the Task ID, the available reason and a Team inspection command

#### Scenario: Reconcile a recorded Task using the same Command ID

- **WHEN** an authorized caller repeats the same creation intent and Command ID
- **THEN** the existing Task is returned and existing Delivery admission rules still apply

#### Scenario: A replacement reservation fails during a matching retry

- **WHEN** a matching committed Task is reconciled and writing its replacement reservation fails
- **THEN** the reservation is rolled back and the recorded Task ID is returned successfully
- **AND** Delivery is unconfirmed and the reserved queue slot is not used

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
