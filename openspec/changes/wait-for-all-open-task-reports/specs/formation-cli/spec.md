# Formation CLI delta

## MODIFIED Requirements

### Requirement: Return the first observed Task Result

The CLI SHALL expose `azami task wait` with optional Task IDs and the
standard verified Member and Team selection. With explicit Task IDs, it SHALL
keep existing target deduplication, authorization, match ordering, Result
redisplay, output and cursor behavior. With omitted IDs it SHALL use the
all-open wait requirements below. Wait SHALL return success at one matching
Report and SHALL leave every Task's state unchanged.

#### Scenario: Return without finishing other reads

- **WHEN** explicit wait finds a Result for one requested Task
- **THEN** wait returns exit 0 without waiting for other Tasks or the rest of that Task's history
- **AND** an expired body does not prevent the Result from satisfying wait

#### Scenario: Explicit targets retain their Result behavior

- **WHEN** a coordinator names a Task that has an eligible stored Result
- **THEN** explicit wait can return that Result again under the existing rules
- **AND** a supplied empty Task ID is rejected as invalid input

## ADDED Requirements

### Requirement: Wait for all readable open Task Reports as the current coordinator

With Task IDs omitted, wait SHALL require the current coordinator seat in
one Team. It SHALL select the earliest qualifying Report by committed sequence
after the cursor across all open Tasks readable under existing Report
authority. The default SHALL match Results. With `--progress` it SHALL match
Progress and Results. The original Task issuer SHALL NOT restrict selection.

#### Scenario: Resume Team work after a coordinator change

- **WHEN** the replacement coordinator starts the same targetless command from their verified seat without a cursor
- **THEN** an eligible Report on an open Task issued by the previous coordinator can match
- **AND** an in-flight invocation from the displaced seat ends with the existing typed authority failure when its seat is invalid

#### Scenario: A regular Member omits Task IDs

- **WHEN** the verified acting seat is a regular Member
- **THEN** wait refuses all-open mode with the existing Team actor failure and points to help for naming explicit Task IDs
- **AND** the refusal discloses no report, inbox or Message metadata

### Requirement: Keep all-open waits live as Tasks change

Each authorized read SHALL discover the current open set. An empty open set
SHALL keep waiting within the original deadline. Selection SHALL cover all
eligible Tasks independent of the explicit batch bound and return at most one
Report with its authorized body or explicit availability outcome. Wait
SHALL reuse the bounded hold, fallback, cancellation and replacement behavior.

#### Scenario: Read an existing match while opening the reader

- **WHEN** the first all-open snapshot contains a matching Report
- **THEN** the initial Execute returns the Report and its body or availability outcome without allocating a reader, even when all reader slots are occupied
- **AND** the invocation uses one successful Prepare and one successful Execute for that read

#### Scenario: An initial unary deadline expires before the wait deadline

- **WHEN** an initial wait request times out but the overall wait still has time
- **THEN** wait prepares again within the original deadline and keeps any verified seat pinned
- **AND** a definitive authority refusal ends the wait immediately

#### Scenario: Work is issued while an empty wait is open

- **WHEN** a coordinator waits with zero open Tasks and a Task added during the wait receives a qualifying Report
- **THEN** the committed Report can wake the same invocation and is returned with its body

#### Scenario: The matching Report is beyond the first sixteen open Tasks

- **WHEN** more than sixteen Tasks are open and the earliest qualifying Report belongs to a Task beyond the first sixteen
- **THEN** wait returns that Report without requiring explicit IDs or another invocation

#### Scenario: An otherwise eligible Task becomes closed or canceled

- **WHEN** a candidate Task closes or is canceled before the body read rechecks open state and the seat remains authorized
- **THEN** wait reselects from its unchanged cursor within the original deadline
- **AND** it returns no Report for that candidate through this mode

#### Scenario: Failed work is reported separately from canceled work

- **WHEN** an open Task has a Result that describes a failure and another Task was canceled
- **THEN** the failure Result can match as a Report for review
- **AND** the canceled Task is outside the wait scope and its cancellation reason is available through authorized `azami task list --all`

### Requirement: Continue all-open wait after closing a Task or with a cursor

The same wait without a cursor SHALL exclude a Task once it is closed. An
all-open `--after` cursor SHALL bind the last returned Report sequence to the
Team, Member, wait mode and Report filter. It SHALL exclude past Reports
and advance only when the selected body or explicit body availability outcome
is ready. Later Reports on an open Task remain eligible.

#### Scenario: Review and close a Task before waiting again

- **WHEN** the coordinator verifies a Result and closes its Task
- **THEN** the same targetless command without a cursor waits for the remaining work

#### Scenario: A cursor skips a Result for a Task left open

- **WHEN** the coordinator leaves Task A open and resumes with the cursor from its last Result
- **THEN** that Result is skipped and a later eligible Report on Task B can match
- **AND** a new Result on Task A can match on a subsequent continuation

#### Scenario: Recover from a lost or mismatched cursor

- **WHEN** a cursor is lost or the coordinator wants to change Report filters
- **THEN** the coordinator can start the desired wait without a cursor, and a previously returned Report on an open Task may match again
- **AND** a cursor supplied for another Team, Member, mode or filter is refused with guidance to use its original scope or start without it

### Requirement: Show next actions for an all-open wait match

A successful all-open wait SHALL identify a Result or Progress and supply
a continuation with the same Team, timeout, Report filter and returned
cursor. A Result SHALL also show the explicit Task close command for use
after verifying the Result. Progress SHALL include no close command.
JSON SHALL provide the commands in `result.next_commands` and the marker in
`result.next_cursor`, omitting `unconfirmed_task_ids`.

#### Scenario: Review an observed Result in either output format

- **WHEN** a coordinator receives a Result
- **THEN** localized text and JSON show the continuation and exact Task close commands
- **AND** wait does not imply that the Report's contents establish success

#### Scenario: Observe a Progress report

- **WHEN** `--progress` yields Progress
- **THEN** the output identifies it as Progress and includes the continuation command without offering Task close

### Requirement: Explain an all-open wait timeout and preserve its arguments

A timeout SHALL retain `task_wait_timeout`, exit 7 and retry safety.
Text and JSON `next_commands` SHALL include a retry with the same Team,
timeout, filter and any supplied cursor, plus a Team-scoped Task list.
The diagnostic SHALL distinguish an empty eligible set from no match in a
nonempty set, using the last authorized snapshot.

#### Scenario: Time runs out with no eligible open work

- **WHEN** the deadline is reached and the last authorized snapshot had zero eligible Tasks
- **THEN** the timeout says no readable open Tasks were found and shows the same wait and the Task list

#### Scenario: Time runs out with open work and a continuation cursor

- **WHEN** the deadline is reached with open Tasks at the last authorized check and no qualifying Report
- **THEN** the timeout states that no matching Report arrived and preserves the cursor in the retry command and failure output

#### Scenario: The deadline arrives before the first authorized snapshot

- **WHEN** the overall wait times out without a confirmed snapshot and with no more specific typed failure
- **THEN** the diagnostic says the open set could not be checked and shows the same retry and Task list without claiming it was empty
