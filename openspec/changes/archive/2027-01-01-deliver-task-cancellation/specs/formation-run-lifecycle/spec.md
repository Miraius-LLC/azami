## ADDED Requirements

### Requirement: Cancel an open Task

The Server SHALL allow the verified current coordinator to cancel an open Task. One transaction SHALL record the cancellation and register one cancellation notice for the Task's current Member. A canceled Task SHALL count as closed when the Team closes, and its earlier Reports and Delivery evidence SHALL remain readable.

#### Scenario: Cancel work without a Result

- **WHEN** the current coordinator cancels an open Task that has no Result and no unresolved Delivery input
- **THEN** the Server records the cancellation and its notice
- **AND** later Reports and work Deliveries for that Task are rejected, and only its cancellation notice remains eligible for input
- **AND** the Task no longer blocks Team closure

#### Scenario: Input to the Task is unresolved

- **WHEN** the coordinator cancels a Task whose admitted Delivery input is unresolved
- **THEN** the Server rejects the command, identifies that Delivery, and leaves the Task open
- **AND** cancellation can succeed after a Receipt, confirmed non-submission, or automatic settlement resolves the input, with the Delivery evidence preserved

#### Scenario: Another Member attempts cancellation

- **WHEN** a Member outside the current coordinator seat attempts cancellation
- **THEN** the Server rejects the command and records nothing

#### Scenario: An authorized reader views the latest cancellation

- **WHEN** the current coordinator or another Member reads Team status
- **THEN** the coordinator can see the Team's latest cancellation and any supplied reason
- **AND** another Member can see cancellations only for Tasks assigned to them

#### Scenario: Retry a committed cancellation

- **WHEN** the same coordinator repeats the cancellation with its original Command ID and content after losing the response
- **THEN** the Server returns the original cancellation and notice without registering another notice
- **AND** a different command against the closed Task is rejected

#### Scenario: The Member's Worker is disconnected

- **WHEN** the coordinator cancels a Task while the Member's Worker is disconnected
- **THEN** the cancellation succeeds and its notice stays recorded for later delivery
- **AND** existing reads show that the notice is undelivered

#### Scenario: The notice cannot be recorded

- **WHEN** the notice cannot commit, including when an active Ledger reader does not support it
- **THEN** neither the cancellation nor the notice is recorded
- **AND** the Task and its Delivery evidence are unchanged

#### Scenario: The Team closes around a notice

- **WHEN** the coordinator closes a Team that has a cancellation notice
- **THEN** unresolved notice input blocks closure until it is resolved
- **AND** a notice that was never admitted receives no input after closure, and its state records that the Team ended before it was sent
- **AND** an admitted notice still accepts a matching late Receipt

### Requirement: Keep a Member seated while cancellation notice input is unresolved

The Server SHALL reject a seating plan that vacates, reseats, or transfers a Member while that Member's cancellation notice has unresolved input, regardless of open Task count. Notice admission and seating SHALL check current state in the transaction that records them.

#### Scenario: Notice input is admitted first

- **WHEN** notice input is admitted before a plan to vacate, reseat, or transfer its Member, including a reseat to the same conversation
- **THEN** the whole plan is rejected with the blocking Delivery while the input is unresolved
- **AND** the cancellation stays recorded and plans for unrelated Members can proceed

#### Scenario: The seat changes first

- **WHEN** a vacate, reseat, or transfer commits before notice input is admitted
- **THEN** the notice accepts no later reservation, binding, or admission and reads show that its destination changed
- **AND** returning to the same window and conversation does not revive it, and it is never redirected to a successor

#### Scenario: The input outcome is settled

- **WHEN** a Receipt, confirmed non-submission, or automatic settlement resolves the notice input
- **THEN** seating can proceed if its other conditions hold
- **AND** settlement does not establish that the agent stopped working
