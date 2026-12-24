## Purpose

Make confirmed window loss, unanswered Task recovery checks, and verified
turn completion without a Report visible to the Team coordinator.

## ADDED Requirements

### Requirement: Notify on confirmed loss of a seated window

In stage 1, Azami SHALL record one notice identity when continuous, current
observations confirm the disappearance of a seated window and its Member
has unfinished Tasks. Its notice SHALL use the Team language, identify
the Member, total Task count, first five Task IDs and remaining count
when applicable, and include the existing rebind command. It SHALL
describe the window loss and leave the status of the work open.

#### Scenario: A continuously observed window disappears

- **WHEN** a complete host layout confirms the identified window is absent across the Node, or a live native observer confirms closure of the same verified ordinary terminal window
- **AND** the placement and Team remain current and have unfinished Tasks
- **THEN** Azami uses the existing direct Message route when a current coordinator seat can be addressed and otherwise retains a minimal pending fact

#### Scenario: Continuity is interrupted or the window moves

- **WHEN** observations disconnect and recover, a Worker or Server is replaced, the window moves, or its prior placement or Team ends before the write
- **THEN** Azami records no window-loss incident for that change

### Requirement: Retain notice and delivery outcomes

Azami SHALL use existing Message and Delivery evidence as the source
for addressed notices. It SHALL retain supplemental facts for incidents
with no addressable recipient or for required evidence that would be
lost on body removal. The current coordinator and authorized Team
Operator SHALL see the applicable facts in Team status.

#### Scenario: The coordinator is absent or the route is unavailable

- **WHEN** a qualifying notice has no addressable coordinator or the verified route to a seated coordinator is temporarily unavailable
- **THEN** Team status shows the corresponding wait from the minimal pending fact or existing Delivery
- **AND** ordinary seating, connection or recovery events wake eligible delivery through the existing route

#### Scenario: The pending notice write fails after the coordinator becomes addressable

- **WHEN** an observation wakes a pending notice and its addressing write fails temporarily
- **THEN** the same live subscription retries addressing with backoff after ordinary dispatch has released its gate
- **AND** recovery keeps the original notice identity and addresses only the current coordinator
- **AND** an unconfirmed commit wakes the possible recipients through ordinary dispatch

#### Scenario: The existing Role retarget path replaces the coordinator

- **WHEN** the current coordinator changes before delivery
- **THEN** the existing retarget path changes recipient only with positive evidence of non-submission under the existing input fence
- **AND** a waiting row with unresolved input or without proof of non-submission keeps its recipient and evidence, including after replay or restart

#### Scenario: The Server stops after commit or the coordinator outlasts retention

- **WHEN** the write commits before a Server stop, the notice retention elapses or the Team ends
- **THEN** a later authorized Team read uses surviving Delivery evidence first and the minimal supplemental fact only where needed
- **AND** expired or ended pending notices remain read-only with the Team history, and neither expiry nor failure creates another notice

### Requirement: Surface an unanswered Task recovery check

In stage 2, Azami SHALL notify the current coordinator once per open
Task Delivery intent when a check published on the current Worker
subscription has no matching response that claimed the same entry
before the existing deadline and still qualifies at the write decision.
The notice SHALL describe the missed check without asserting input or turn start.

#### Scenario: A published check goes unanswered

- **WHEN** either the subscription or the notification wake first claims expiry of the same published and unanswered check
- **AND** the Node, generation, Delivery head and open Task still qualify at the write decision
- **THEN** Azami records one notice through the existing route and continues ordinary recovery
- **AND** the other expiry path cannot consume the check or record another notice
- **AND** a matching response arriving after that expiry claim cannot suppress the notice, even if it arrives before the notice writer runs

#### Scenario: The response claims the check before storage is available

- **WHEN** the matching response claims the check before the deadline and is still waiting on the Ledger
- **THEN** neither the subscription nor the notification wake can claim expiry or record a missed-check notice

#### Scenario: A check was never published or is resolved

- **WHEN** the subscription is unpolled, a schedule is unarmed after restart, a matching response claims the same entry before the deadline, including a response reporting ordinary capacity or placement waiting, or the check or head is superseded
- **THEN** Azami records no missed-check notice for that schedule or check
- **AND** overdue capacity waits without a published check and attempted input with an unknown outcome keep their existing display and recovery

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
- **AND** the line reports observed facts even when the coordinator may have no reason to intervene

#### Scenario: Completion or absence of a Report cannot be established

- **WHEN** only a Stop hook or an activity change is observed, the completed status is missing, a continuation or structured wait is known, the start or Report boundary is ambiguous, or the placement or Task changes
- **THEN** Azami records no notice and leaves normal work unchanged
