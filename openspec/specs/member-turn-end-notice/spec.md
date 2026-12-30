# member-turn-end-notice Specification

## Purpose

Make confirmed window loss visible to the Team coordinator and preserve
ordinary recovery after unanswered Task recovery checks.

## Requirements

### Requirement: Notify on confirmed loss of a seated window

Azami SHALL record one notice identity when continuous, current
observations confirm the disappearance of a seated window and its Member
has unfinished Tasks. Its notice SHALL use the Team language, identify
the Member, total Task count, first five Task IDs and remaining count
when applicable, and include the existing rebind command. It SHALL
describe the window loss and leave the status of the work open.

#### Scenario: A continuously observed window disappears

- **WHEN** a complete host layout confirms the identified window is absent across the Node, or a live native observer confirms closure of the same verified ordinary terminal window
- **AND** the placement and Team remain current and have unfinished Tasks
- **THEN** Azami uses the existing direct Message route when a current coordinator seat can be addressed and otherwise retains a minimal pending fact

#### Scenario: A native closure was accepted but the Ledger could not be read

- **WHEN** a live native observer confirms a closure and a temporary Ledger error prevents checking its seat
- **THEN** the next heartbeat that can read the seat retries the same closure while the observation generation remains current
- **AND** the retry uses the original notice identity and does not duplicate an earlier notice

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

### Requirement: Recover from an unanswered Task recovery check

Azami SHALL release an expired, unanswered read-only check once when
the current subscription consumes it. Expiry alone SHALL create no
coordinator notice or authority to enter input.

#### Scenario: A published check expires without a matching response

- **WHEN** the current subscription consumes the expired entry
- **THEN** ordinary recovery can publish another read-only check
- **AND** a response for the expired check cannot complete the replacement

#### Scenario: The matching response already owns the entry

- **WHEN** the matching response has claimed the entry and is waiting on the Ledger
- **THEN** expiry leaves it in processing, including for capacity or placement waits

#### Scenario: No current check was published

- **WHEN** the subscription is unpolled, the schedule is unarmed after restart, or the response belongs to an earlier check or generation
- **THEN** none of those states grants new input authority
- **AND** capacity waits and unknown input retain their existing display and recovery

### Requirement: Keep an unavailable terminal inventory unconfirmed

A terminal inventory timeout SHALL withhold input and seating evidence for unverified windows. Existing verified conversation continuity MAY remain available within its existing limit. A timeout MUST NOT establish window loss.

#### Scenario: An inventory reply misses its deadline

- **WHEN** the terminal adapter times out while reading the layout
- **THEN** unverified windows remain unavailable for input and new seating
- **AND** the partial view does not produce window-loss notices
- **AND** Member status reports the missing conversation evidence as `not_observed`; `session_mismatch` means two known conversations differ

#### Scenario: The next successful inventory confirms or restores the window

- **WHEN** a complete terminal inventory arrives on the same observation subscription
- **THEN** a seated window still absent qualifies for the existing confirmation and notice checks
- **AND** a matching input-ready window can resume ordinary delivery recovery
