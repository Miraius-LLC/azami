# Formation Run lifecycle delta

## Purpose

Coordinate bounded work across Nodes from the start of a Formation Run
through Delivery, Member reporting, and coordinator closure.

## ADDED Requirements

### Requirement: Start a Run from a TOML Formation

The server SHALL validate a TOML Formation before starting a Run. Each
successful start SHALL record the Formation definition digest, azami
version, and policy version with the Run.

#### Scenario: Start a valid Formation

- **WHEN** an authorized client starts a Run from a valid Formation
- **THEN** the server returns a Run identifier and records one Run-start Event with the three version facts
- **AND** repeating the same start command with the same command ID returns the same Run identifier

#### Scenario: Reject an invalid Formation

- **WHEN** a client submits a malformed Formation or a Formation with an unknown TOML key
- **THEN** validation reports the error and its location and creates no Run

### Requirement: Seat Members in existing Herdr sessions

An authorized client SHALL be able to seat the coordinator and other
Members in existing Claude Code and Codex sessions in Herdr panes on
connected Nodes. The server SHALL record each Member and Role in the Run
with their seating facts.

#### Scenario: Seat agents on different Nodes

- **WHEN** the coordinator and Members are attached to existing sessions on different Nodes
- **THEN** their seating records identify the Role, provider, requested and effective models, agent CLI version, Node, and pane
- **AND** the sessions share the same Run identifier

#### Scenario: Reject a session that cannot be attached

- **WHEN** the selected session is unavailable or its Node is disconnected
- **THEN** the request reports that the session cannot be attached and creates no Member for it

### Requirement: Create a bounded Assignment

The server SHALL accept Assignment creation from the Run's coordinator
for a Member seated in that Run. An Assignment SHALL include a summary,
a scope, and acceptance criteria. An empty list of editable paths SHALL
represent read-only work.

#### Scenario: Create and dispatch work

- **WHEN** the coordinator assigns a seated Member a valid scope and acceptance criteria
- **THEN** the server records one Assignment and schedules its Message for Delivery to that Member

#### Scenario: Reject invalid work

- **WHEN** the request lacks acceptance criteria, targets a Member of another Run, or comes from a caller without the coordinator's authority
- **THEN** the server rejects it without creating an Assignment or dispatching a Message

### Requirement: Record Delivery Receipts and Assignment acknowledgment

The server SHALL retain the `sent`, `received`, and `turn_started`
Delivery Receipts and their sources. Assignment acknowledgment SHALL
be recorded as a distinct transition. Only evidence from an agent-side
hook SHALL establish `turn_started`.

#### Scenario: Deliver an Assignment across Nodes

- **WHEN** the server dispatches the Message, the destination Worker hands it to the pane, and the agent-side hook confirms the turn
- **THEN** the ledger records server acceptance as `sent`, Worker handoff as `received`, and agent acceptance as `turn_started`
- **AND** each Receipt identifies its source and belongs to the same Delivery

#### Scenario: Observe a pane without agent confirmation

- **WHEN** a Worker reports a pane observation without an agent-side Receipt
- **THEN** the observation is available as supporting evidence and the Delivery remains without a confirmed `turn_started` Receipt

#### Scenario: Acknowledge work separately

- **WHEN** the assigned Member acknowledges the Assignment
- **THEN** the server records an acknowledgment Event associated with that Assignment
- **AND** receiving a Delivery Receipt alone does not record acknowledgment

### Requirement: Hand over an open Assignment after a Role changes occupant

Only the seated assignee SHALL acknowledge or report on an Assignment,
in either order. The coordinator SHALL transfer an open Assignment to
the new occupant of the assignee's Role through an explicit Event that
records the coordinator, successor, and time. The Assignment SHALL
keep its identifier and history. The successor SHALL acknowledge the
Assignment separately from the previous Member.

#### Scenario: Hand over work to the new occupant

- **WHEN** the coordinator records a handover for an open Assignment after a new Member occupies the assignee's Role
- **THEN** the Assignment keeps its identifier and earlier acknowledgments and reports in its history
- **AND** the successor can acknowledge or report in either order
- **AND** each report retains the identity of the Member who wrote it

#### Scenario: Reject work from a displaced Member

- **WHEN** the previous Member attempts to acknowledge or report on the Assignment after losing the Role
- **THEN** the server rejects the request and records no acknowledgment or report
- **AND** the new occupant cannot acknowledge or report until the handover is recorded

#### Scenario: Reject an invalid handover

- **WHEN** a caller other than the coordinator attempts a handover, the target is not the new occupant, or the Assignment is closed
- **THEN** the server rejects the request and leaves the Assignment and its history unchanged

### Requirement: Report on an Assignment and close it

The assigned Member SHALL be able to record progress and results on an
open Assignment. The coordinator SHALL be able to see each report and to
record closure after evaluating the result against the Assignment's
acceptance criteria.

#### Scenario: Report progress and a result

- **WHEN** the Member submits a progress report and later a result
- **THEN** both reports appear for the coordinator against the same Assignment
- **AND** the Assignment remains open for the coordinator's decision

#### Scenario: Close after reviewing the result

- **WHEN** the coordinator accepts the result against the recorded criteria and closes the Assignment
- **THEN** the server records closure and the current state shows the Assignment as closed
- **AND** its reports, Delivery Receipts, and transition history remain available

#### Scenario: Reject closure by an unauthorized caller

- **WHEN** a caller without the coordinator's authority attempts to close the Assignment
- **THEN** the server rejects the request and the Assignment state and history remain unchanged

### Requirement: Preserve ledger facts and current state

The server SHALL record lifecycle Events with the shared event envelope
and update current-state projections in the same transaction. A projection
rebuilt from the ledger SHALL reproduce the same lifecycle state, including
after eligible content expires.

#### Scenario: Compare independently connected clients

- **WHEN** a second authorized client reads a Run after a Member reports and the coordinator closes the Assignment
- **THEN** both clients see the same Run, seating, Assignment state, Receipt facts, and reports available to them

#### Scenario: Rebuild a Run after content expiry

- **WHEN** a report body reaches its retention limit and the server rebuilds the Run projection
- **THEN** the projections retain the same identities, Assignment closure, report metadata, and Delivery Receipt facts
- **AND** the expired body is no longer returned

### Requirement: Reconcile an interrupted lifecycle without duplicates

The server SHALL serialize Assignment writes and make command retries
idempotent by command ID. After a server or Worker restart, the Run SHALL
continue with the same Assignment, Delivery, and report identities and
recorded evidence.

#### Scenario: Retry a report after losing the response

- **WHEN** the server records a report but the Member retries the same command ID after losing the response
- **THEN** the server returns the recorded outcome and the ledger contains one report for that command

#### Scenario: Restart the server with work in flight

- **WHEN** the server restarts with a pending Delivery or an in-flight report, and clients and Workers reconnect
- **THEN** the Run continues with the same identities and evidence
- **AND** it completes a pending Delivery once when evidence proves no input was submitted, or reconciles confirmed input without resubmitting
- **AND** if input may have occurred and evidence is inconclusive, it leaves the Delivery visibly unconfirmed without submitting again
- **AND** a retried report retains its original command identity and any recorded outcome

#### Scenario: Restart a Worker after pane handoff

- **WHEN** a Worker restarts after handing off the Message to the pane while the handoff result is unresolved at the server
- **THEN** reconnect reconciliation recovers the recorded handoff or agent evidence for the same Delivery without injecting the Message again
- **AND** a missing result remains unresolved while the available evidence is insufficient to confirm the handoff

### Requirement: Record candidate and review evidence

The server SHALL retain a candidate commit and its review evidence in the
Assignment history. Recording this evidence SHALL leave repository refs
untouched.

#### Scenario: Read the recorded evidence

- **WHEN** an authorized caller records the repository, base and head commits, reviewer, verdict, and typed evidence references
- **THEN** the coordinator and a second authorized client can retrieve the record from the ledger
- **AND** the source and target repository refs remain at their previous commits

### Requirement: Demonstrate the Phase 1 lifecycle across three Nodes

The Phase 1 acceptance Run SHALL use a single SQLite-backed server and
three Nodes on the same Tailscale tailnet.

#### Scenario: Complete a Run with cross-Node Delivery and recovery

- **WHEN** one x86-64 Linux Node and two Arm64 macOS Nodes register their Workers with the same server
- **AND** an authorized client validates a TOML Formation and starts one Run
- **THEN** the ledger contains a resource report for each Worker handshake
- **AND** at least one Member is seated in an existing Herdr session on each Node, with a Member in the coordinator Role and Members using both Claude Code and Codex
- **AND** a coordinator delivers an Assignment across Nodes, receives a report, and closes the Assignment
- **AND** a second client sees the same lifecycle history and recorded candidate and review evidence
- **AND** separate server and Worker restart trials preserve Delivery identity and recorded evidence and demonstrate the recovery cases below

#### Scenario: Recover an in-flight Delivery from recorded evidence

- **WHEN** the server or Worker reconnects after a restart while a Delivery is in flight
- **THEN** it preserves the original Delivery identity and recorded evidence
- **AND** it completes handoff once if prior evidence proves no input occurred
- **AND** it reconciles a confirmed handoff without resubmitting
- **AND** it exposes an unconfirmed outcome without additional input if input may have occurred and the evidence is inconclusive
