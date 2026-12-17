# Spec Delta

## Purpose

Keep a Member's seat on the branch of its verified conversation lineage
where the person most recently submitted a prompt.

## ADDED Requirements

### Requirement: Follow a verified human submission

A seat move SHALL require UserPromptSubmit tied to an ordered,
positively verified human ingress. The Worker SHALL verify the enrolled
Node, same OS user, launch generation, caller marker, registration,
socket peer and lineage. A native, agent or unclassified submission
SHALL NOT move a seat.

#### Scenario: The person uses the background fork

- **WHEN** a person submits a later verified prompt from a background branch of the seated conversation
- **THEN** the seat moves to that branch without a separate human recovery action

#### Scenario: The person alternates between live branches

- **WHEN** a person submits in B, then A, then B within the same verified lineage
- **THEN** the seat follows each accepted human submission in order
- **AND** each move creates a new placement without reviving earlier authorizations or reservations
- **AND** an older delayed hook cannot displace the latest placement

#### Scenario: Delivery or ambiguous evidence reaches another branch

- **WHEN** a Task, Message, agent turn or origin-unverified submission fires UserPromptSubmit
- **THEN** the seat stays at its existing placement
- **AND** the existence of a fork, shared history, or an unframed prompt alone does not authorize a move

### Requirement: Fence retirement and notify once

The shared writer SHALL commit the new placement, retire earlier CLI
access and dispatch, and register one coordinator notification for that
move. It SHALL recheck the latest submission and verified target before
commit. Lookup by original Command ID and intent SHALL return the
recorded outcome without moving the seat or notifying again.

#### Scenario: The coordinator's seat moves

- **WHEN** a verified human submission moves the coordinator's seat
- **THEN** the move notification uses the new current coordinator placement
- **AND** the turn started by the notification does not move the seat

#### Scenario: The target changes or the response is lost

- **WHEN** the target revision changes before the final check, or the submission evidence is stale after Worker replacement
- **THEN** the writer refuses the stale move
- **AND** a lost reply after a committed move can be reconciled without another write

### Requirement: Restrict successors to proven-unsent work

The move SHALL retain accepted, unresolved and started attempts and
late Receipts on the original Delivery. It SHALL move only definitively
unsent Task work and current eligible Message notices without admission,
at most once. Notice handoff SHALL preserve the Message, deadline, slot
and retry state. Ordinary Coordinator rebind SHALL NOT gain the
Owner notice handoff.

#### Scenario: Old input admission or transfer wins first

- **WHEN** old input admission commits first
- **THEN** that attempt stays on the original Delivery
- **AND** if the seat move commits first, old input admission fails and eligible successor work is offered only at the new placement
