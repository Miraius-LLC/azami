# Team interface delta

## MODIFIED Requirements

### Requirement: Explicit operation targets

Team close and team abandon-input SHALL require explicit Team targets.
Task cancel and task close SHALL require explicit Task IDs. Task create
SHALL require an explicit recipient Member. In Stage 2, irreversible Team writes,
including close, rename and abandon-input, SHALL require an explicit
immutable Team ID. A unique default SHALL NOT satisfy these write requirements.

#### Scenario: One Task is not implicit cancellation

- **WHEN** task cancel omits its Task and only one eligible Task exists
- **THEN** it rejects the invocation with explicit-target guidance

#### Scenario: Coordinator accepts work

- **WHEN** the coordinator invokes task close without a Task
- **THEN** the CLI asks for an explicit Task before making a write
