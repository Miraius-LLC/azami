## MODIFIED Requirements

### Requirement: Read Task defaults

The parser SHALL accept an optional `[task_defaults]` table containing
`touching` and `acceptance` arrays of strings. Each omitted array SHALL default
to an empty list. Task creation SHALL record only explicitly supplied
criteria, even when the Formation suggests criteria.

#### Scenario: Upgrade a definition from v0.0.2

- **WHEN** a version 1 definition uses `[assignment_defaults]`
- **THEN** the parser rejects the old table at its source location and tells the reader to replace it with `[task_defaults]` while keeping `version = 1`

#### Scenario: Omit the defaults table

- **WHEN** a valid definition omits `[task_defaults]`
- **THEN** the definition has empty touching and acceptance defaults

#### Scenario: No acceptance criteria supplied

- **WHEN** a Task is created without criteria in a Team whose Formation suggests criteria
- **THEN** the Task has no recorded acceptance criteria
