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

#### Scenario: Observations return for Tasks deferred before their first offer

- **WHEN** multiple Tasks were deferred before any offer because their observations were unavailable
- **AND** the Worker verifies their current destinations on its existing subscription
- **THEN** the Server can issue the first read-only checks without waiting for the scheduled retry
- **AND** a committed deferral and a matching restored observation wake recovery from the earliest known waiting registration
- **AND** the next eligible Task in the same scan page can be checked as the preceding offer settles
- **AND** each Task still requires the existing recovery and input admission checks

#### Scenario: An initial observation wait has no saved window ID

- **WHEN** the seat has no saved window ID and the Worker again verifies its pane and conversation on the same subscription
- **THEN** the Server can issue the first read-only check before the scheduled retry for that seat
- **AND** the same existing input admission checks apply to the resulting offer

#### Scenario: A refused Task waits on a seat without a saved window ID

- **WHEN** a Task is refused before input and its seat has no saved window ID
- **AND** before the scheduled retry, the Worker verifies the same pane and conversation with a new binding revision or that conversation finishes a turn in the pane
- **THEN** the Server can issue one read-only check before that retry
- **AND** a different pane or conversation does not advance the check
- **AND** later observations do not advance another check for that Delivery before that retry

#### Scenario: A capacity check ends with an unavailable observation

- **WHEN** a read-only capacity check ends because its destination observation is unavailable
- **AND** no newer capacity report has replaced the evidence that triggered the check
- **THEN** the Server may reuse that evidence to check another waiting destination on the same subscription
- **AND** any newer capacity report still controls whether another check can proceed

#### Scenario: An earlier waiting position cannot make progress

- **WHEN** observation wakes include an earlier invalidated or temporarily unavailable Task and later ready Tasks
- **THEN** the Server checks those known positions without walking the intervening history
- **AND** new observation wakes wait for the current batch of positions to settle
- **AND** the ordinary history and capacity scan positions retain their progress

#### Scenario: Earlier work still holds a restored window

- **WHEN** a Task's destination has been verified again and earlier work still holds its Delivery order
- **THEN** the Server keeps the waiting registration position and revisits it when earlier work makes progress or the seat changes
- **AND** the ordering wait does not cause the Server to reread that position on each timer tick
- **AND** ready work in other windows can proceed
- **AND** the Task still requires the existing recovery and input admission checks

#### Scenario: A restored Task waits for a known cancellation notice

- **WHEN** the recovery scan identifies an eligible earlier cancellation notice for the Task's window
- **THEN** the Server can reserve that notice directly using the same generation, destination, and ordering checks
- **AND** the Server waits for publication before offering the Task

#### Scenario: Cancellation history precedes a pending notice

- **WHEN** a subscription has a verified destination with pending cancellation notices
- **THEN** discovery can advance across multiple pages of settled registrations in one bounded pass
- **AND** publication preserves the scan position on the subscription
- **AND** notices for the same window retain their order
- **AND** already discovered notices can follow publication of the preceding notice without waiting for another scan interval
- **AND** a notice skipped while its window is unverified remains eligible when the window is verified again

#### Scenario: A read-only recovery reply is lost

- **WHEN** a recovery check expires without a Worker response
- **THEN** the Server retains the Task's observation recovery position or the capacity evidence still owned by that check
- **AND** the expired check cannot authorize input
- **AND** the remaining observation checks and the ordinary scan can advance before retrying the unanswered check
- **AND** during recovery, a later Task for the same window cannot overtake an earlier Task awaiting its first offer after an observation gap

#### Scenario: The window observation changes before a cancellation reservation commits

- **WHEN** the Server detects changed window evidence while reserving an earlier Task cancellation
- **AND** the Worker generation remains current
- **THEN** the Server skips the stale reservation and preserves the restored Task's recovery position
- **AND** the Server rechecks the pending cancellation and Task when usable evidence becomes available

#### Scenario: The window observation changes before Task recovery commits

- **WHEN** the Server detects changed window evidence before committing a Task reoffer or the result of a read-only recovery check
- **AND** the Worker generation remains current
- **THEN** the Server leaves the subscription open and discards only the work based on that observation
- **AND** the Server retains the candidate or check position and checks the Task again when usable evidence returns

#### Scenario: A replacement subscription restores pending first observation checks

- **WHEN** a Worker starts a new subscription and reports a usable observation for a Task still awaiting its first offer
- **THEN** the Server finds the Task's saved registration during the subscription's reoffer scan and resumes its observation check from that position
- **AND** the check preserves the original destination and the order of earlier work
- **AND** a Task whose previous check lacked an observation can be checked again immediately when the replacement subscription verifies the same destination
- **AND** an unverified destination and a capacity wait retain their existing retry policies
