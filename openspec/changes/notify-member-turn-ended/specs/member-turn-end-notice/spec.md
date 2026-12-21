## Purpose

Make confirmed window loss, unanswered Task recovery checks, and verified
turn completion without a Report visible to the Team coordinator.

## ADDED Requirements

### Requirement: Notify on confirmed loss of a seated window

In stage 1, Azami SHALL record one incident when continuous, current
observations confirm the disappearance of a seated window and its Member
has unfinished Tasks. Its notice SHALL use the Team language, identify
the Member, total Task count, first five Task IDs and remaining count
when applicable, and include the existing rebind command. It SHALL
describe the window loss and leave the status of the work open.

#### Scenario: A continuously observed window disappears

- **WHEN** a complete host layout confirms the identified window is absent across the Node, or a live native observer confirms closure of the same verified ordinary terminal window
- **AND** the placement and Team remain current and have unfinished Tasks
- **THEN** Azami records one incident and uses the existing direct Message route when a current coordinator seat can be addressed

#### Scenario: Continuity is interrupted or the window moves

- **WHEN** observations disconnect and recover, a Worker or Server is replaced, the window moves, or its prior placement or Team ends before the write
- **THEN** Azami records no window-loss incident for that change

### Requirement: Retain notice and delivery outcomes

Azami SHALL persist one incident per qualifying notice identity, even
without an addressable coordinator. The current Team coordinator and
authorized Team Operator SHALL see the minimal facts and routing outcome
in Team status across Message expiry and restart. Authors SHALL retain
access to their own committed Report and Message outcomes.


#### Scenario: The coordinator is absent or the route is unavailable

- **WHEN** a qualifying incident commits without a coordinator placement or with a placed coordinator whose route is temporarily unavailable
- **THEN** Team status shows the corresponding wait and the existing seating, connection or recovery event wakes eligible delivery
- **AND** any addressed Message and Delivery retain their existing identities and require a verified route before input

#### Scenario: The coordinator changes while the notice waits

- **WHEN** the current coordinator changes before delivery
- **THEN** a stale placement cannot receive new input
- **AND** the successor can inspect the incident through authorized Team status and can receive one rendering while it is in retention only if the earlier delivery is known to have had no input admission
- **AND** an unresolved admitted outcome stays visible and prevents another rendering

#### Scenario: The Server stops after commit or the coordinator outlasts retention

- **WHEN** the write commits before a Server stop, or the notice body expires before a coordinator can read it
- **THEN** a later authorized Team read shows the persisted incident and outcome
- **AND** ordinary recovery wakes any eligible retained delivery and creates no notice about the failed or expired notice

### Requirement: Surface an unanswered Task recovery check

In stage 2, Azami SHALL notify the current coordinator once per open
Task Delivery intent when a check published on the current Worker
subscription receives no matching response by the existing response
deadline and still qualifies at the write decision. The notice SHALL
describe the missed check without asserting input or turn start.

#### Scenario: A published check goes unanswered

- **WHEN** the deadline expires for a published check and the same Node, generation, check ID, Delivery head and open Task still qualify
- **THEN** Azami records one incident and uses the existing delivery-failure Message route
- **AND** repeated expiry and retry create no second notice for that intent

#### Scenario: A check was never published or is resolved

- **WHEN** the subscription is unpolled, a schedule is unarmed after restart, a matching response arrives including ordinary capacity or placement waiting, or the check or head is superseded
- **THEN** Azami records no missed-check notice for that schedule or check
- **AND** the established recovery and uncertain-input rules continue

### Requirement: Notify on verified turn completion

In stage 3, Azami SHALL record at most one notice per Team and Task
since the latest committed Progress or Result, including before the
first Report. Require a verified final completion, one open Task on the
same verified seat at both turn boundaries and no matching Report through
the notice decision. The notice SHALL state the Member, Task, observed
completion time and lack of a new Report.


#### Scenario: A supported owned turn completes without reporting

- **WHEN** the owned Codex App Server verifies a matching start and final completed status for the same turn and the Task, placement and Report boundary still qualify
- **THEN** Azami records one notice and uses the native direct route, including without Herdr
- **AND** repeated events, a lost acknowledgement and another completion without a new Report keep the original identity

#### Scenario: Completion or absence of a Report cannot be established

- **WHEN** only a Stop hook or an activity change is observed, the completed status is missing, a continuation or structured wait is known, the start or Report boundary is ambiguous, or the placement or Task changes
- **THEN** Azami records no notice and leaves normal work unchanged
