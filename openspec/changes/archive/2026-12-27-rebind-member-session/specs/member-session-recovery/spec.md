## Purpose

Let a coordinator replace a stale agent session while preserving the same
Member, open work, and evidence of earlier Delivery attempts.

## ADDED Requirements

### Requirement: Resolve the rebind Member selector within the selected Team

For a fresh preview or confirmation, the CLI SHALL select an exact seated
Member ID before trying an exact occupied Role ID in the authorized Team.
It SHALL report an unresolved target separately from a preview with no
eligible replacement. Preview and recovery commands SHALL show the resolved
Member ID. Read-only reconciliation SHALL use the original Member ID.

#### Scenario: A Role differs from the Member ID

- **WHEN** a coordinator previews a rebind using an occupied Role ID
- **THEN** the preview identifies the Member holding that Role and uses its exact Member ID in the confirmation command
- **AND** a confirmation reference cannot retarget the placement if the Role occupant changes

### Requirement: Refresh the window of an unchanged conversation

When current authenticated Worker observations show the exact conversation
at its recorded Node and pane in a different window, and the old window
is absent from the current layout, the Server SHALL update the seat's
window and resume pending direct delivery. It SHALL verify the evidence
through commit and preserve the placement and Delivery history.

#### Scenario: The same conversation returns after a machine restart

- **WHEN** the Worker reports a new window for the same conversation in its recorded pane and the old window is absent
- **THEN** the seat's window changes and pending Messages, Reports, and notices can be offered to the new window
- **AND** the same rule applies to a coordinator's seat

#### Scenario: The observation cannot prove continuity

- **WHEN** the conversation differs, the old window is still present, or the observation is no longer current
- **THEN** the Server does not refresh the window

### Requirement: Follow an ended Claude conversation to another ordinary terminal

An enrolled Worker SHALL identify a replacement by the same verified Claude
Code conversation and report the exact predecessor pane and binding only
after confirming the old process generation ended. The Server SHALL verify
that the destination still carries that evidence and the predecessor still
holds the seat before moving the existing Member on the same Node.

#### Scenario: The sole verified conversation returns in a different window

- **WHEN** the same Worker verifies that the prior process ended and observes one verified replacement for the same conversation
- **THEN** the seat follows the replacement and pending delivery is reconciled through the existing rebind

#### Scenario: The Worker cannot select a proved successor

- **WHEN** the Worker sees two windows for the conversation, has lost the predecessor because the Worker process was replaced, or observes a third binding after the intermediate binding ended without taking the seat
- **THEN** the seat stays at its recorded binding until an eligible recovery is performed

### Requirement: Explicitly confirm one replacement placement

An authenticated coordinator of an active Team SHALL confirm an exact
Team, Member, old placement Event, and new binding revision on the same
enrolled Node. The Server SHALL commit only the shown tuple, comparing
current authority and both placements under a live observation guard
held through COMMIT. It SHALL preserve the Member ID and Role and
invalidate the earlier placement's authority.

#### Scenario: Confirm an unexpired reference after Server replacement

- **WHEN** the preview saves a candidate and the caller supplies its eight-digit reference before the five-minute expiry
- **THEN** the Server verifies the original authority and placement before committing the exact saved destination
- **AND** a replacement Server requires a fresh verified observation of the same Node, pane and session, then guards the new revision through COMMIT
- **AND** a used reference continues to identify its original outcome for authorized reconciliation after expiry

#### Scenario: Reboot changes the target and session identifiers

- **WHEN** the current coordinator selects an exact verified replacement and complete current Worker observation proves the old target absent or its session changed
- **THEN** the same Member and Role are seated on the new binding
- **AND** an optional display label cannot select or authorize it

#### Scenario: Evidence is absent or changes before commit

- **WHEN** the old session is unknown, the Worker reconnects, either binding changes, or the coordinator, Team, Node or old placement loses eligibility before final verification
- **THEN** no placement or Delivery is changed
- **AND** completing the request cannot replace the tuple that the coordinator confirmed

#### Scenario: Disconnect wins before final verification

- **WHEN** the Worker subscription drops before the final guarded check and cleanup of its observation has not yet run
- **THEN** the check treats that connection generation as ineligible immediately
- **AND** no rebind, Command ID outcome or Delivery change is recorded

#### Scenario: Session A returns after the Member was rebound to B

- **WHEN** a session returns to the original native identity after rebind
- **THEN** old placement proof cannot read or write, and the old binding cannot obtain fresh Member proof for the current placement
- **AND** a later explicit verified rebind to A uses a new placement Event and does not revive the old proof

#### Scenario: Existing private Messages follow the retained Member identity

- **WHEN** the coordinator confirms the rebind and the replacement verifies its new placement
- **THEN** it can read the same Member's unexpired Messages
- **AND** expired Messages, another Member's Messages, and their bodies in the picker remain unavailable

### Requirement: Keep replacement Delivery in the existing lineage

The Server SHALL preserve Task identity and history. Explicit rebind SHALL
be the only operation here that may change a Delivery destination within
its existing lineage. It SHALL fence old offers and link any successor in
the same write. A changed-destination successor requires definitive
non-submission for the head's exact confirmed admission and valid
ordinary recovery evidence for all ancestors. Input SHALL recheck
current placement, Task and all prior attempts.

#### Scenario: Definitive non-submission permits a replacement

- **WHEN** the head has definitive non-submission for its exact admission, the ancestors pass the existing recovery checks, the Task is open with no Report, and the new placement is confirmed
- **THEN** one new Delivery ID retains the original Message, Task generation and root and points to the confirmed placement
- **AND** replay returns that same ID and a later deferral uses ordinary same-destination recovery

#### Scenario: Before-admission proof is on an ancestor or on the head

- **WHEN** an ancestor ended safely before admission and the head has definitive non-submission for its exact admission
- **THEN** the ancestor can satisfy the existing lineage checks
- **AND** when the head itself has no admission, no changed-destination successor is registered

#### Scenario: Prior input evidence is ambiguous or unavailable

- **WHEN** evidence consists only of a pre-admission fence, binding change or expiry, or the lineage or admission is ambiguous, mismatched, unresolved or abandoned
- **THEN** the Task remains available with the prior state and no replacement Delivery is registered

#### Scenario: A Report or old input admission races with recovery

- **WHEN** a Report, cancellation, or old input admission wins before successor input is permitted
- **THEN** the successor cannot submit input unless the Task and all prior attempts still meet the rebind conditions
- **AND** the fenced old offer cannot obtain new input admission

### Requirement: Retire old offers without losing evidence

Retirement SHALL permanently exclude the old placement's Delivery head
from ordinary recovery, reoffer and admission, even if the target becomes
current again. Evidence and Receipt history SHALL remain available.
The existing Task projection SHALL exclude retired offers from pending
input. The rebind result SHALL show the restored seat and how to read
any Task whose input was not resent.

#### Scenario: Recovery scan after A to B to A

- **WHEN** a head was deferred before admission on A and a later placement returns to the same A target
- **THEN** the ordinary recovery scanner creates no successor for the retired head and it cannot be reoffered or admitted
- **AND** an eligible head belonging to the current placement can recover through the ordinary scanner

#### Scenario: A Task is available without a pending send

- **WHEN** rebind restores a seat without resending a Task
- **THEN** the result says the seat is restored and directs the caller to read that Task in `azami task list`
- **AND** the retired offer is not shown as pending input, while an unresolved admission retains the existing Receipt inspection and Operator guidance

### Requirement: Preserve Receipt evidence for the original attempt

A genuine late Receipt for unresolved old input SHALL be validated
against the enrolled Worker connection and original admission, session
and correlation. It SHALL update only the original Delivery and SHALL
NOT acknowledge a successor or authorize another submission.

#### Scenario: Valid Receipt arrives after rebind

- **WHEN** a Worker reconnects and submits a genuine Receipt matching the original unresolved admission after rebind
- **THEN** the old Delivery records that Receipt only

#### Scenario: Evidence contradicts confirmed non-submission

- **WHEN** Receipt evidence contradicts definitive non-submission or fails the original admission correlation
- **THEN** the existing rejection and diagnosis apply without changing any successor

### Requirement: Rank verified replacement candidates by context

The preview SHALL rank the verified previous window first, then an exact
Role label or the previous target when no window is stored, then same-Team
workspaces and remaining candidates. Workspace grouping and other same-owner
Team seat annotations SHALL require the recorded window, or a matching
target and session for older seats. This context affects only the preview.

#### Scenario: Another Team has a seat in a verified replacement window

- **WHEN** the coordinator previews a rebind and a verified candidate already has a seat in another active Team of the same owner
- **THEN** the preview retains the candidate, ranks it by window, Role label and workspace evidence, and identifies the other Team and Member
- **AND** it does not identify seats belonging to another owner or change the existing reference and commit checks

#### Scenario: A host supplies no workspace evidence

- **WHEN** a candidate neither matches the previous window or Role label nor has a workspace observed for the selected Team
- **THEN** the preview shows it with the remaining candidates

#### Scenario: A legacy target now belongs to another session

- **WHEN** a seat recorded only a target and session, and the host reports that target with a different session
- **THEN** that seat does not establish a Team workspace or appear as a current occupant of the new window
