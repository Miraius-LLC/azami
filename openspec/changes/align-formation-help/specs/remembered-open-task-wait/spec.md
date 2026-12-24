## ADDED Requirements

### Requirement: Replay Task waits from the beginning

Task wait SHALL accept `--after=0` with explicit Task targets and in
all-open mode. Replay SHALL start at the beginning of the authorized
Report history for the selected targets and filter.

#### Scenario: Replay a named Task

- **WHEN** an authorized caller names a Task and supplies `--after=0`
- **THEN** wait returns the first qualifying Report for that Task if one exists
- **AND** its returned continuation resumes after that Report
