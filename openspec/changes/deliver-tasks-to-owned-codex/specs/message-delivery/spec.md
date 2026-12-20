## ADDED Requirements

### Requirement: Deliver a Task to a live owned Codex conversation

Azami SHALL make a Task eligible for automatic Delivery once its assignee
is seated on a verified, connected owned Codex launch that supports input
and turn-start evidence. It SHALL use the existing Delivery and one input
admission at the current placement. The owner SHALL submit to its exact
thread over the verified stdio connection.

#### Scenario: Deliver the first Task without human input

- **GIVEN** an idle owned Codex conversation is seated as a Member before its first prompt
- **WHEN** the coordinator assigns a Task to that Member
- **THEN** the Delivery starts one turn without a prompt or per-Task action from the user
- **AND** the conversation can read the Task and submit a Result through the existing owned tools

#### Scenario: Defer while the owner is busy

- **WHEN** a draft, edit, pending human input, starting or running turn, or unresolved provider approval or question is present
- **THEN** Azami preserves the interaction and defers automatic input through the existing Delivery lifecycle
- **AND** it does not inject input into that turn or answer the approval

#### Scenario: Lose authority before writing

- **WHEN** the connection, launch or placement is invalidated before its applicable admission boundary, or its input permit expires before submission
- **THEN** Azami sends no provider input under that authority
- **AND** a repeated provider thread ID does not authorize a replacement launch

### Requirement: Confirm the owned turn and preserve uncertain outcomes

Azami SHALL accept a turn-start Receipt for this route only when the
verified owner correlates an accepted turn-start notification with the
exact admitted request, provider turn and owned thread. It SHALL retain
the original Delivery, admission and Receipt command identity for
reconciliation through the existing lifecycle.

#### Scenario: Record correlated start evidence once

- **WHEN** the accepted response and matching turn-start notification establish the turn on the admitted launch
- **THEN** Azami durably records one turn-start Receipt with owned-provider provenance
- **AND** later duplicate evidence or replay cannot add another Receipt or authorize new input

#### Scenario: Lose the response after a possible submission

- **WHEN** input might have reached the provider and positive evidence is missing
- **THEN** Azami keeps the original attempt uncertain without sending the Task again
- **AND** only verified non-submission can make it eligible for the existing successor recovery rules

### Requirement: Qualify automatic owned Codex Delivery before retiring stock seats

Azami SHALL preserve existing eligible Delivery routes until automatic
owned Codex Delivery is qualified and the separate stock Codex retirement
gate passes. An unqualified owned target SHALL remain manual. Verified
evidence from an already admitted old Delivery SHALL reconcile only that
admission on its original Ledger.

#### Scenario: Serve mixed routes before enabling retirement

- **WHEN** automatic owned Codex Delivery is unavailable or still being qualified
- **THEN** eligible stock and Claude Code routes remain available under their existing authority
- **AND** a manual owned target receives no input permit or automatic Receipt
