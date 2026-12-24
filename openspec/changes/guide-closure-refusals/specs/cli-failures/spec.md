## ADDED Requirements

### Requirement: Actionable closure refusals

Closure and Member removal diagnostics SHALL explain the blocker in English and Japanese and direct the caller to an applicable existing command.

#### Scenario: Task closure lacks a Result or is waiting for an input outcome

- **WHEN** Task closure is refused for a missing Result
- **THEN** the diagnostic explains that cancellation with a reason can end the Task when no Result will follow
- **AND** when input is still unresolved, the diagnostic explains when to repeat the original close and includes its original Command ID and target

#### Scenario: Team closure or Member removal is blocked

- **WHEN** open Tasks prevent Team closure or Member removal
- **THEN** the diagnostic points to Team status and explains which Tasks to close or cancel
- **AND** a missing target, an ambiguous name, and an occupied Role are described distinctly
