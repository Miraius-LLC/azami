## Purpose

Give the current coordinator a timely signal when a Member ends a turn
with an open Task and leaves no new Azami Report.

## ADDED Requirements

### Requirement: Notify on verified turn evidence

Azami SHALL record one direct Message for a verified main turn with one
unambiguous open Task at its start and end and no committed Progress or
Result for that Task by the assigned Member during the observed turn.
The recipient SHALL be the current coordinator of that Team. The line
SHALL identify the Member, Task, and observed end time.

#### Scenario: A Member ends a turn without reporting

- **WHEN** Claude Code or Codex emits a matching turn-end signal from a verified seat
- **AND** exactly one Task remains open for that Member and no matching Report was committed during the observed turn
- **THEN** the coordinator receives a single Azami Message through the direct native route, including when Herdr is absent

#### Scenario: A previously observed turn is delivered again

- **WHEN** the same turn-end signal is repeated or the acknowledgement of the Message write is lost
- **THEN** Azami uses the same Message identity and records no second Message

#### Scenario: The turn or assignment no longer qualifies

- **WHEN** a matching Report committed before the notice decision, the Task was closed, cancelled or reassigned, the Team ended, the seat changed, or the turn evidence is incomplete or superseded
- **THEN** Azami records no notice and leaves the Task and seats as they are

### Requirement: Describe only observed activity

Azami SHALL omit the notice when structured evidence shows pending human
input, approval, background work, or a scheduled continuation. When the
reason cannot be established, the line SHALL describe only the turn-end
signal and the lack of a Report as of that observation.

#### Scenario: Activity alone is inconclusive

- **WHEN** a window becomes idle, disappears, or loses its observation without verified turn-end evidence
- **THEN** Azami sends no notice and starts no periodic check

#### Scenario: A turn ends while an external process may still be running

- **WHEN** otherwise qualifying turn evidence cannot reveal whether a detached build or a reply in ordinary chat is pending
- **THEN** the notice leaves that reason unspecified and asks for neither a restart nor a resubmission
