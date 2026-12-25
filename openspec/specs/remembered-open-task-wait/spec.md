# remembered-open-task-wait Specification

## Purpose

Remember authorized coordinator wait positions and define the default authorized Task Report and Message reads.

## Requirements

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

#### Scenario: A printed Report's position cannot be saved
- **WHEN** an all-open wait without an explicit cursor successfully prints a Report but cannot open or save the local checkpoint
- **THEN** the CLI SHALL print one line on stderr explaining how to continue with the explicit cursor and select a safe absolute state directory via `XDG_STATE_HOME`
- **AND** the successful Report output and its exit status SHALL be preserved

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

### Requirement: Default to the latest received Message
Message read without an ID or explicit history option SHALL return at most one
Message in descending Ledger sequence for one verified recipient. Multiple
applicable seats SHALL stop with bounded authorized Team candidates.

#### Scenario: Repeat a default read
- **WHEN** a recipient repeats a successful default read
- **THEN** the CLI SHALL return the latest received Message at each read and keep no local read state

#### Scenario: Browse the same history page
- **WHEN** the caller repeats a history page with the same token
- **THEN** the CLI SHALL display the Messages in that page again, with expired body metadata preserved

#### Scenario: Read an exact Message or use paging options
- **WHEN** the caller supplies a Message ID or requests a history page
- **THEN** the CLI SHALL preserve exact reads and the existing history continuation contract

### Requirement: Replay Task waits from the beginning

Task wait SHALL accept `--after=0` with explicit Task targets and in
all-open mode. Replay SHALL start at the beginning of the authorized
Report history for the selected targets and filter.

#### Scenario: Replay a named Task

- **WHEN** an authorized caller names a Task and supplies `--after=0`
- **THEN** wait returns the first qualifying Report for that Task if one exists
- **AND** its returned continuation resumes after that Report

### Requirement: Read and return Reports through prepared wait

A Task wait SHALL read under the prepared authority for the pinned seat
and placement. Explicit Task waits SHALL read bounded ordered groups and
advance each Task position only through consumed reports. A matching
Report SHALL carry its identity, any retained body, and the continuation
cursor. Explicit waits SHALL identify other Tasks as unconfirmed. All-open
wait SHALL leave that field absent.

#### Scenario: A bounded group has a match before its last Task

- **WHEN** a seated caller waits on explicit Tasks and an ordered group contains a qualifying Report
- **THEN** the wait SHALL return that Report under current authority and SHALL NOT advance past unread Reports or mark other Tasks as confirmed

#### Scenario: A held wait resumes

- **WHEN** a held wait loses its connection before the deadline and the same seat is verified again
- **THEN** the wait SHALL resume with its original cursor and deadline and remain interruptible

#### Scenario: The current sweep has more work

- **WHEN** targets remain unvisited, a continuation remains unread, or new evidence appears
- **THEN** the wait SHALL allow immediate reads
- **AND** an idle sweep MAY use a bounded held read and SHALL back off when no new evidence is available
