## Purpose

Let a coordinator replace a stale agent session while preserving the same
Member, open work, and evidence of earlier Delivery attempts.

## ADDED Requirements

### Requirement: Explicitly confirm one replacement placement

An authenticated coordinator of an active Team SHALL confirm an exact
Team, Member, old placement Event, and new binding revision on the same
enrolled Node. The Server SHALL commit only the shown tuple, comparing
current authority and both placements under a live observation guard
held through COMMIT. It SHALL preserve the Member ID and Role and
invalidate the earlier placement's authority.

#### Scenario: Reboot changes the target and session identifiers

- **WHEN** the current coordinator selects an exact verified replacement and complete current Worker observation proves the old target absent or its session changed
- **THEN** the same Member and Role are seated on the new binding
- **AND** an optional display label cannot select or authorize it

#### Scenario: Evidence is absent or changes before commit

- **WHEN** the old session is unknown, the Worker reconnects, either binding changes, or the coordinator, Team, Node or old placement loses eligibility before final verification
- **THEN** no placement or Delivery is changed
- **AND** completing the request cannot replace the tuple that the coordinator confirmed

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
its existing lineage. It SHALL fence old offers and link any successor
in the same write. A changed-destination successor requires recorded
definitive non-submission correlated to confirmed prior admissions.
The Worker SHALL obtain input only after current placement, Task and all
prior attempts are rechecked.

#### Scenario: Definitive non-submission permits a replacement

- **WHEN** the current lineage head and prior attempts meet the admission evidence requirement, the Task is still open with no Report, and the new placement is confirmed
- **THEN** one new Delivery ID retains the original Message, Task generation and root and points to the confirmed placement
- **AND** replay returns that same ID and a later deferral uses ordinary same-destination recovery

#### Scenario: Prior input evidence is ambiguous or unavailable

- **WHEN** evidence consists only of a pre-admission fence, binding change or expiry, or the lineage or admission is ambiguous, mismatched, unresolved or abandoned
- **THEN** the Task remains available with the prior state and no replacement Delivery is registered

#### Scenario: A Report or old input admission races with recovery

- **WHEN** a Report, cancellation, or old input admission wins before successor input is permitted
- **THEN** the successor cannot submit input unless the Task and all prior attempts still meet the rebind conditions
- **AND** the fenced old offer cannot obtain new input admission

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
