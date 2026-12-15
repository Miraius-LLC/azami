## ADDED Requirements

### Requirement: Identify recorded writes when output fails

If the server returns success for a Task write or Team creation and writing its result fails, the CLI SHALL report the completed action and its Command ID with a read-only inspection command. It SHALL keep the `output_failed` code, exit status 74 and unsafe retry classification.

#### Scenario: Output fails after a Task has been recorded

- **WHEN** a Task creation result cannot be written after a successful response
- **THEN** the diagnostic identifies the recorded Task and its Command ID
- **AND** the next command inspects the Team

#### Scenario: Output fails after Team creation

- **WHEN** a Team creation result cannot be written after a successful response
- **THEN** the diagnostic identifies the new Team and its Command ID
- **AND** the next command reads the new Team with explicit Operator authority

### Requirement: Identify receipt hook settings failures

A hook settings failure SHALL identify the affected provider and the local reason when known, without exposing settings contents. Syntax errors, permission failures, a held settings lock and a concurrent file edit SHALL remain distinguishable. A failure after publication has changed the first provider SHALL describe that partial update.

#### Scenario: Refuse invalid Codex settings

- **WHEN** Codex hooks settings cannot be parsed as JSON
- **THEN** the diagnostic identifies Codex and the JSON error position
- **AND** the instruction directs the caller to fix the settings and repeat the intended hooks command
