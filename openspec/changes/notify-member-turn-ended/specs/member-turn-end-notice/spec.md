## Purpose

Give the coordinator a timely signal when a Member ends a verified turn
without a new Report or an undelivered Task misses its recovery check.
Confirmed window loss is the second stage.

## ADDED Requirements

### Requirement: Notify on verified turn evidence

In the first stage, Azami SHALL record one direct Message for a verified
main turn with one unambiguous open Task at its start and end and no
committed Progress or Result for that Task by the assigned Member during
the observed turn. The recipient SHALL be the current coordinator of
that Team. The line SHALL identify the Member, Task, and observed end
time.

#### Scenario: A Member ends a turn without reporting

- **WHEN** Claude Code or Codex emits a matching turn-end signal from a verified seat
- **AND** exactly one Task remains open for that Member and no matching Report was committed during the observed turn
- **THEN** the coordinator receives a single Azami Message through the direct native route, including when Herdr is absent

#### Scenario: A previously observed turn is delivered again

- **WHEN** the same turn-end signal is repeated or the acknowledgement of the Message write is lost
- **THEN** Azami uses the same Message identity and records no second Message

#### Scenario: Another qualifying turn ends without a new Report

- **WHEN** Azami already recorded a notice for the same Team and Task since its latest committed Progress or Result, or before its first Report
- **THEN** Azami records no new notice until the next Progress or Result

#### Scenario: The turn or assignment no longer qualifies

- **WHEN** a matching Report committed before the notice decision, the Task was closed, cancelled or reassigned, the Team ended, the seat changed, or the turn evidence is incomplete or superseded
- **THEN** Azami records no notice and leaves the Task and seats as they are

### Requirement: Describe only observed turn activity

Azami SHALL omit the notice when structured evidence shows pending human
input, approval, background work, or a scheduled continuation. When the
reason cannot be established, the line SHALL describe only the turn-end
signal and the lack of a Report as of that observation.

#### Scenario: Activity alone is inconclusive for turn notices

- **WHEN** a window becomes idle, disappears, or loses its observation without verified turn-end evidence
- **THEN** Azami sends no turn-end notice and starts no periodic check

#### Scenario: A turn ends while an external process may still be running

- **WHEN** otherwise qualifying turn evidence cannot reveal whether a detached build or a reply in ordinary chat is pending
- **THEN** the notice leaves that reason unspecified and asks for neither a restart nor a resubmission

### Requirement: Surface a missed Task recovery check

In the first stage, Azami SHALL notify the current coordinator once for
an open Task's Delivery intent if its scheduled recovery check made no
progress by the end of the existing check-response budget. The notice
SHALL distinguish the missed check from input or turn-start evidence.

#### Scenario: The original Task is still waiting

- **WHEN** the budget for a scheduled check expires with no progress on the same delivery head
- **AND** the Task, head and recipient are still eligible at the write decision
- **THEN** Azami records one delivery-failure Message naming the Task, assignee and missed check time
- **AND** later overdue checks, reconnect and repeated writes for the same Delivery intent do not create another notice

#### Scenario: Progress supersedes the missed check

- **WHEN** readiness advances, the head is replaced, handoff is recorded, or the Task stops qualifying before the notice decision
- **THEN** Azami records no notice for the old check and leaves the established recovery rules in force

### Requirement: Notify on confirmed loss of a seated window

In the second stage, Azami SHALL send one direct Message to the current
coordinator when continuous observations confirm loss of a current seat's
window and the Member has unfinished Tasks. The message SHALL use the Team
language and identify the Member, total Task count, first five Task IDs,
remaining count when applicable and the existing rebind command. It SHALL
describe the missing window without claiming that work stopped.

#### Scenario: A continuously observed window disappears

- **WHEN** a complete current snapshot no longer contains the previously observed seated window at any pane on the Node and all panes have window IDs
- **AND** the placement is still current, has unfinished Tasks, and its loss has no previously recorded notice
- **THEN** Azami records and sends one Message to the coordinator by the existing direct route

#### Scenario: An observation baseline changes

- **WHEN** observation continuity is lost or restored, or the Worker or Server is replaced
- **THEN** Azami establishes a baseline and records no window-loss notices for missing windows in that baseline

#### Scenario: The seat has already changed

- **WHEN** the window moves to another pane, or when the prior placement or Team was removed before the notice decision
- **THEN** Azami records no window-loss notice

### Requirement: Preserve work for an unverified coordinator seat

Azami SHALL preserve a committed Report or Message and its original
Delivery identity while the intended coordinator's seat cannot be
verified. It SHALL expose the wait to the author through the existing
read or response surface and hold any explanatory coordinator notice
until a verified route is available.

#### Scenario: Several submissions wait for a coordinator

- **WHEN** Reports or Messages commit while the coordinator is known but the seat cannot be verified
- **THEN** their original deliveries remain waiting, with at most one explanatory notice for that placement failure
- **AND** Azami does not attempt input to an unverified window or notify another recipient

#### Scenario: The coordinator's seat becomes verifiable

- **WHEN** fresh evidence verifies the current coordinator seat
- **THEN** the existing direct queue resumes delivery of the original waiting records, preserving their identities and existing input rules
- **AND** the explanatory notice is suppressed if its waiting work was already superseded
