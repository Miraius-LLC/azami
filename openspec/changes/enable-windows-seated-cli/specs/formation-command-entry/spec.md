## ADDED Requirements

### Requirement: Run the seated CLI in a verified Windows conversation

The Windows CLI SHALL verify a process-owned conversation through the local
Worker and use the shared Formation entry for supported seated operations.

#### Scenario: Complete seated work on Windows

- **WHEN** verified Windows callers submit a Task Result, close the Task, and close the Team from their authorized seats
- **THEN** the CLI prepares and executes each permitted operation with the calling conversation's placement
- **AND** an unverified caller cannot execute a seated command

#### Scenario: Operation needs a platform-specific runtime

- **WHEN** an operation requires a runtime that is unavailable on Windows
- **THEN** the CLI identifies the unavailable operation
