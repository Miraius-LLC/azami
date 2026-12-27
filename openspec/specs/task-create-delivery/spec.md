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

### Requirement: Reconcile Codex pickup for the original Task Delivery

For an admitted Codex Task, the Worker SHALL use exact native pickup or
hook evidence to settle the original Delivery. Queue acceptance establishes
queueing. A matching turn-start hook establishes agent start. Reconciliation
SHALL preserve the original admission and avoid issuing a second input.

#### Scenario: A Codex Task starts before the submission result is settled

- **WHEN** the queue call returns or loses its reply and matching pickup evidence identifies the original admitted Task and native conversation
- **THEN** the Worker records the corresponding existing Receipt and later Team reads show the confirmed stage
- **AND** only the original input is sent

#### Scenario: The exact evidence is missing

- **WHEN** the queue accepted input but no exact pickup evidence is available, or the only evidence belongs to another Delivery or conversation
- **THEN** the Worker does not infer a Receipt or issue a second input
- **AND** the Delivery remains unconfirmed until matching evidence arrives

### Requirement: Advance deferred Task recovery after observation returns

After a Task's recovery check reports unavailable observation, the
Server SHALL advance the next read-only check when newer evidence
verifies the same window and conversation. The Task SHALL still use
the existing recovery and input admission rules.

#### Scenario: The original destination is verified again before the retry is due

- **WHEN** the Worker verifies the original window and conversation with a new binding revision
- **THEN** the Server can recheck readiness before the prior retry deadline
- **AND** further observations do not advance another check for that Delivery before that deadline
- **AND** at most one successor is authorized under the existing rules

#### Scenario: The Worker observes a different destination

- **WHEN** the new observation identifies a different window or conversation
- **THEN** that observation does not advance the original Task's recovery check

#### Scenario: Observations arrive while recovery scans earlier Tasks

- **WHEN** windows are updated while the Server scans deferred Tasks
- **THEN** observation updates do not restart the scan or keep later pages from being read
