## ADDED Requirements

### Requirement: Report a Task cancellation separately from its notice

`azami task cancel` SHALL confirm the recorded cancellation and show the notice's Delivery and the state established by the response. JSON output SHALL keep the canceled Task and Command ID apart from the notice's Message ID, Delivery ID, and state. Canceling a Task SHALL require no separate send, stop, or acknowledgement command.

#### Scenario: Return before the Member sees the cancellation

- **WHEN** the cancellation commits and nothing confirms that the notice reached the Member
- **THEN** the command succeeds with the notice identity and only the state supported by evidence
- **AND** the terminal output says that the notice does not confirm that prior work stopped

#### Scenario: Read notice history

- **WHEN** the coordinator or the canceled Task's Member reads `azami task list --all` past the original Task entry
- **THEN** the cancellation, its notice, and the notice's Delivery evidence can be found under that Task in Ledger order
- **AND** other Members cannot read the cancellation reason or notice details

#### Scenario: Inspect work and cancellation Receipts

- **WHEN** a read returns Receipts for both the original work Delivery and its cancellation notice
- **THEN** each Receipt carries its own Delivery ID
- **AND** confirmation of the original work is never presented as confirmation of the cancellation

### Requirement: Guide a Report on a closed Task to its history

A new Report on a closed or canceled Task SHALL fail with `task_already_closed` and give `azami task list --all` for the acting Team as the next command.

#### Scenario: Report after cancellation

- **WHEN** a Member submits a new Report for a canceled Task
- **THEN** the next command reads that Team's Task history, which includes the cancellation
- **AND** the failure does not suggest resubmitting the Report or acting with another authority

#### Scenario: Report after ordinary closure

- **WHEN** a Member submits a new Report for a Task closed after its Result
- **THEN** the same guidance applies without claiming that the Task was canceled
