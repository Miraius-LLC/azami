# Formation CLI delta

## MODIFIED Requirements

### Requirement: Return the first observed Task Result

The CLI SHALL expose `azami task wait` with optional Task IDs and the
standard verified Member and Team selection. With explicit Task IDs, it SHALL
keep existing target deduplication, authorization, match ordering, Result
redisplay, output and cursor behavior. With omitted IDs it SHALL use the
open-issued wait requirements below. Wait SHALL return success at one matching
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

### Requirement: Wait for Reports on open Tasks issued by the acting coordinator

With Task IDs omitted, wait SHALL select a verified coordinator seat in one
Team. Each read SHALL match the earliest qualifying Report by committed
sequence after the cursor, considering only open Tasks originally issued by
that Member. The default SHALL match Results. With --progress it SHALL
match Progress and Results.

#### Scenario: A regular Member omits Task IDs

- **WHEN** the verified acting seat is a regular Member
- **THEN** wait refuses the open-issued mode with the existing Team actor failure and points to help for explicit Task IDs
- **AND** no report, inbox, Message or other Team metadata is disclosed by the refusal

### Requirement: Keep open-issued waits live as Tasks change

Each authorized read SHALL discover the current open set. A zero-Task
snapshot SHALL keep waiting within the original deadline. Open-issued
selection SHALL cover all eligible Tasks, independent of the explicit batch
bound, and return at most one Report. Wait SHALL reuse the bounded hold,
fallback, cancellation and replacement behavior.

#### Scenario: Return one authorized Report body

- **WHEN** a selected Report is ready to return
- **THEN** wait verifies current authority and open state and returns the Report with its authorized body or explicit body availability outcome

#### Scenario: Work is issued while an empty wait is open

- **WHEN** the coordinator starts targetless wait with zero open Tasks, then issues a Task that receives a qualifying Report
- **THEN** the committed Report can wake the same invocation and is returned with its body

#### Scenario: The matching Report belongs to the seventeenth open Task

- **WHEN** more than sixteen Tasks are open and the earliest qualifying Report belongs to a Task beyond the first sixteen
- **THEN** wait returns that Report without requiring explicit IDs or another invocation

#### Scenario: An otherwise eligible Task closes during body selection

- **WHEN** a candidate Task is closed or canceled before the body read verifies open state and the seat remains authorized
- **THEN** wait reselects from its unchanged cursor within the original deadline
- **AND** it does not return the closed or canceled Task's Report through this mode

### Requirement: Continue an open-issued wait past returned Reports

An open-issued --after cursor SHALL bind the last returned Report sequence
to the Team, Member, wait mode and Report filter. It SHALL exclude previously
returned Results and Progress and advance only with a Report whose body or
explicit body availability outcome is ready. Later Reports on an open Task
remain eligible.

#### Scenario: An open Task would otherwise return the same Result repeatedly

- **WHEN** a coordinator has received a Result from Task A, leaves A open, and passes the returned cursor on the next open-issued wait
- **THEN** the same Result from A is skipped and a later qualifying Report from Task B is returned
- **AND** a new Result from A can be returned on a subsequent continuation

#### Scenario: Cursor belongs to a different filter or scope

- **WHEN** a supplied cursor belongs to another Team, Member, wait mode or Report filter
- **THEN** wait rejects it with an argument failure and explains how to resume the original wait or start a new one
- **AND** no Report body is returned


### Requirement: Show the next open-issued wait command

Text success SHALL show a shell-quoted continuation command with the same
Team, timeout and filter, and without Task IDs. JSON success SHALL expose
`result.next_cursor` in one result. Success SHALL NOT present an inventory of
other Tasks. Failures after cursor validation SHALL preserve the last
returned position under the wait error contract.

#### Scenario: Continue after a successful wait

- **WHEN** the coordinator receives a matching Report in open-issued mode
- **THEN** the shown command passes its cursor as one --after argument
- **AND** the command preserves the resolved Team and the selected Report filter
