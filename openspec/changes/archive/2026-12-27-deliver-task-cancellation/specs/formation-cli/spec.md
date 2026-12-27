## ADDED Requirements

### Requirement: Expose cancellation notice status through existing commands

`azami task cancel` SHALL retain its existing authorization and arguments and report cancellation separately from notice Delivery. Its response SHALL identify the registered Message and Delivery. Existing inbox and Run status SHALL expose notice purpose, canceled Task, and available evidence to authorized readers. No new send, stop, or acknowledgement command SHALL be required.

#### Scenario: Return before the Member sees cancellation

- **WHEN** cancellation and notice intent commit but no handoff or turn acceptance is confirmed
- **THEN** cancel succeeds with the notice identity and only the dispatch state supported by evidence
- **AND** output does not claim that the Member saw the notice or stopped working
- **AND** JSON keeps cancellation outcome and notice evidence separate

#### Scenario: Read notice history after the assignment entry

- **WHEN** a Member or coordinator reads inbox after the original Task's cursor
- **THEN** the cancellation notice and subsequent visible Delivery facts can be discovered with their ledger sequence and purpose
- **AND** unrelated Members cannot read the cancellation reason or notice details

#### Scenario: Inspect work and cancellation Receipts

- **WHEN** status or inbox contains evidence for both a work Delivery and its cancellation notice
- **THEN** each Receipt is associated with its own Delivery ID and purpose
- **AND** acceptance of the old work is never presented as acceptance of the cancellation

### Requirement: Guide closed-Task recovery without requesting another Report

A closed-Task Report failure SHALL retain `task_already_closed`, retry safety, and exit status, and guide the caller to inbox using its already selected Run and Member. Cancel help and Member guidance SHALL explain that cancellation records terminal work state and schedules a notice but does not stop tools, roll back effects, or guarantee immediate attention.

#### Scenario: Report after cancellation

- **WHEN** a Member submits a new Report for a canceled Task
- **THEN** the failure points to inbox for that Run and Member to inspect cancellation and current work
- **AND** it does not suggest retrying the same Report or switching to Operator credentials

#### Scenario: Fail after ordinary accepted closure

- **WHEN** a Member submits a new Report for a Task closed by acceptance rather than cancellation
- **THEN** the same closed-Task guidance applies without falsely claiming a cancellation reason
