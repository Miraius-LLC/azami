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

### Requirement: Default to the latest authorized Task Report
Task read SHALL select a verified Team and a Task before ordering Reports.
An omitted Task ID is allowed for a single open Task held by the selected
Member. Ambiguous selections SHALL stop and include a bounded list of
authorized candidates.

#### Scenario: Select the latest within one Task
- **WHEN** a Task read has one authorized target and no explicit history option
- **THEN** it SHALL return the single latest Report by Ledger sequence, with unavailable body metadata preserved

#### Scenario: Read paged Report history
- **WHEN** the caller selects history or specifies a paging option
- **THEN** the read SHALL use the existing ascending history and continuation contract

### Requirement: Default to the newest unread received Message
Message read without an ID or explicit history option SHALL read the newest
unread received Message for one verified recipient. Multiple applicable
seats SHALL stop with bounded authorized Team candidates.

#### Scenario: Read Messages independently
- **WHEN** an exact, historical or default read successfully publishes received Messages
- **THEN** only the displayed Messages SHALL be marked read for that local recipient after successful output
- **AND** the CLI SHALL continue to expose exact IDs, paged history and expired body state

#### Scenario: Display of a Message fails
- **WHEN** rendering, writing or flushing output fails
- **THEN** the affected Message SHALL remain unread
