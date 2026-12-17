## ADDED Requirements

### Requirement: Explain verified defaults
Help and bundled skills SHALL show that a coordinator can wait for all open
Tasks without giving Task IDs, that Task write and read can omit a uniquely
held open Task, and that Member show can inspect the caller's own seats.

#### Scenario: Coordinator waits without enumerating Tasks
- **WHEN** a coordinator uses the all-open wait from one verified Team seat
- **THEN** help and skills SHALL show the selector-free form and how to select a Team on ambiguity

### Requirement: Remember authorized open Task wait positions
The CLI SHALL remember an all-open wait position separately for each verified
origin, Team, Member, placement and filter after successful Report output.
Explicit Task targets and explicit continuation cursors SHALL remain independent.

#### Scenario: Read the next Report after a restart
- **WHEN** the coordinator repeats an all-open wait without an explicit cursor
- **AND** the Server confirms the saved position belongs to the same authorized history, placement and Report filter
- **THEN** wait SHALL start after the saved Report, including when it remains open

#### Scenario: The Ledger cannot confirm the saved position
- **WHEN** the selected history does not confirm the saved position or the Server cannot check it
- **THEN** the CLI and Server SHALL ignore that saved position without granting additional access

#### Scenario: Output does not finish
- **WHEN** rendering, writing, or flushing the Report output fails
- **THEN** the CLI SHALL preserve the previous saved position

#### Scenario: The caller changes the wait mode or supplies an explicit cursor
- **WHEN** the caller changes between Results-only and Progress, selects another seat, or supplies an explicit cursor or Task ID
- **THEN** the CLI SHALL NOT apply a saved position from a different scope or to explicit traversal

#### Scenario: The local position is unavailable
- **WHEN** the local path fails ownership, permission or file type checks
- **THEN** the CLI SHALL ignore the local position
- **AND** a returned Report SHALL include a continuation command with an explicit cursor that remains usable if saving fails

#### Scenario: The coordinator starts another conversation
- **WHEN** a new conversation has a new placement
- **THEN** help and the coordinator skill SHALL explain that wait starts from the beginning and give the replay command for a conversation that keeps its placement
