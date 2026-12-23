# Formation Run lifecycle delta

## Purpose

Coordinate bounded work across Nodes from the start of a Formation Run
through Delivery, Member reporting, and coordinator closure.

## ADDED Requirements

### Requirement: Start a Run from a TOML Formation

The server SHALL validate a TOML Formation before starting a Run. Each
successful start SHALL record the Formation definition digest, Azami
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
in either order. The current coordinator MAY explicitly hand over an
open Assignment to the new occupant of the assignee's Role. An Operator
MAY perform the same handover in an authorized atomic Role transfer. Each
handover SHALL record the successor, acting identity, and Event time,
preserve the Assignment's identifier and history, and retain separate
acknowledgments for the previous Member and successor.

#### Scenario: Hand over work to the new occupant

- **WHEN** the coordinator records a handover for an open Assignment after a new Member occupies the assignee's Role
- **THEN** the `assignment_handed_over` Event records the coordinator, successor, and Event time
- **AND** the Assignment keeps its identifier and earlier acknowledgments and reports
- **AND** the successor can acknowledge or report in either order and acknowledges separately from the previous Member
- **AND** each report retains the identity of its author

#### Scenario: Hand over work in an Operator's transfer

- **WHEN** the owning Operator transfers a Role and names its open Assignments
- **THEN** each `assignment_handed_over_by_operator` Event records the Operator, successor, Event time, and Assignment in the transfer transaction
- **AND** replay grants the successor the same authority as a coordinator handover

#### Scenario: Reject work from a displaced Member

- **WHEN** the previous Member attempts to acknowledge or report after losing the Role
- **THEN** the server rejects the request and records no acknowledgment or report
- **AND** the new occupant cannot acknowledge or report until the handover is recorded

#### Scenario: Reject an invalid handover

- **WHEN** the caller lacks handover authority, the Operator requests a standalone handover, the target is not the new occupant, or the Assignment is closed
- **THEN** the server rejects the request and leaves the Assignment and its history unchanged

### Requirement: Report on an Assignment and close it

The assigned Member SHALL be able to record progress and results on an
open Assignment. The coordinator SHALL be able to read each report.
The result acceptance path SHALL close work only when the coordinator
accepts the result against its recorded criteria. Closure SHALL preserve
reports, Receipts, and transition history. Repository integration is
independent of this decision.

#### Scenario: Report progress and a result

- **WHEN** the Member submits a progress report and later a result
- **THEN** both reports appear for the coordinator against the same Assignment
- **AND** the reports alone leave the Assignment open

#### Scenario: Close after reviewing the result

- **WHEN** the coordinator accepts the result of an Assignment against its recorded criteria
- **THEN** the server records the existing `assignment_closed` Event with that coordinator in its `by` field
- **AND** the current state shows the Assignment as closed and its earlier reports, Delivery Receipts, and transition history remain available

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

### Requirement: Authorize Run lifecycle actors

Only the authenticated Operator SHALL be authorized to create a Formation's
first Run. A current coordinator Member MAY start another Run of the same
Formation owned by the same Operator. Either actor MAY change seating or
end an existing Run they control. Events SHALL record the authenticated
actor separately from Run ownership.

#### Scenario: Start the first Run as an Operator

- **WHEN** an authenticated Operator creates the first Run of a Formation they are authorized to use
- **THEN** the server records that Operator as the new Run's owner and start actor

#### Scenario: Start a follow-on Run as the current coordinator

- **WHEN** the current coordinator Member of an active Run starts another Run of the same Formation
- **THEN** the new Run retains the source Run's Operator as its owner
- **AND** the start Event records the coordinator Member as actor and identifies the source Run

#### Scenario: Refuse a coordinator's start outside their authority

- **WHEN** a coordinator Member attempts to create a first Run, start from a different Formation, or change the owning Operator
- **THEN** the server returns `run_actor_required` and records no new Run, seating Events, or command result

#### Scenario: Change or end an existing Run

- **WHEN** its authenticated Operator or current coordinator Member submits a valid seating or end command
- **THEN** the server applies the same state rules and records the actual actor

#### Scenario: Reject expired or displaced Member authority

- **WHEN** the supplied Member token is invalid, expired, or bound to a replaced session
- **THEN** the server rejects the credential without mutating the Run
- **AND** the shared client reports `client_member_credential_rejected` (exit 15) and directs the caller back to the Worker without replaying the command or switching actors

### Requirement: Start a Run with initial seating

The server SHALL accept initial seating with one Run start command.
It SHALL validate the Formation, the coordinator seat, and every requested
Role and session before committing the Run start, all seating Events, and
the command result in one transaction.

#### Scenario: Start with multiple Members

- **WHEN** an authorized client starts a Run with eligible sessions in distinct Roles, including the coordinator
- **THEN** the server commits one `run_started_with_communication` and the associated `member_seated_with_actor` Events and returns the Run and Member identifiers together
- **AND** the start Event's version-1 payload stores `start` (the existing start facts), `operator_id` (the owning Operator), and `communication_tag` (the resolved language tag)
- **AND** the start and all initial seating envelopes record the same authenticated caller as `actor`
- **AND** an authorized matching retry returns the same identifiers and sequences

#### Scenario: Recover the original Run communication tag

- **WHEN** a Run is replayed after the repository communication setting changes
- **THEN** the server restores the tag recorded at Run start
- **AND** replay of a legacy `run_started` Event leaves the recorded tag absent

#### Scenario: Reject an invalid initial seat

- **WHEN** any requested seat is invalid or the coordinator seat is missing
- **THEN** the server creates no Run, seating Events, or command result
- **AND** the CLI reports `invalid_arguments` for a malformed request or `target_session_ineligible` for an unavailable session, identifying the affected entry or missing Role

### Requirement: Apply a confirmed seating plan atomically

The server SHALL accept additions, removals, transfers, and reseats for an active
Run in one command with its expected revision. It SHALL reject a stale
revision with `seating_plan_stale` after a seating Event or a change to an
affected Member's open Assignment set. A valid plan SHALL commit all Events
and the command result together, with no partial seating or handover.

#### Scenario: Apply multiple Role changes together

- **WHEN** an authorized Operator or coordinator Member applies a current plan with valid additions, removals, and transfers
- **THEN** the Ledger commits `seating_plan_applied` with the actor and the corresponding seating, vacancy, transfer, and handover Events together
- **AND** an authorized matching retry returns the same outcome without another write, even after the Run revision advances

#### Scenario: Reject a plan when one entry fails

- **WHEN** one entry is rejected even though other entries are valid
- **THEN** the server applies no entries and saves no command result
- **AND** the CLI reports the applicable stable code, the request entry index and Role, and the affected Assignment when relevant

#### Scenario: Reject a previously confirmed revision

- **WHEN** a new plan uses an earlier seating-plan revision after seating or an affected Member's set of open Assignments changed
- **THEN** the server returns `seating_plan_stale` and the current revision without writing any Event
- **AND** the CLI reports exit status 5 and directs the caller to refresh and confirm the plan again

#### Scenario: Preserve a plan through unrelated work

- **WHEN** reports arrive or open Assignments change only for Members outside the plan, with no seating change
- **THEN** those Events leave the seating-plan revision unchanged

### Requirement: Validate seating against current Worker observations

A new start or seating command SHALL carry the observed binding
revision for each placement's target Node, pane, and session. The server
SHALL validate each target against its current Worker observation before
committing any Events. A removal without a placement has no target
observation precondition. The Run's seating-plan revision remains a
separate precondition for updates to an existing Run. A matching
authorized retry SHALL return the saved outcome without rechecking
live observations.

#### Scenario: Reject an outdated session binding

- **WHEN** a target binding has changed since observation, is stale, or is unavailable
- **THEN** the server returns `target_session_ineligible` for that entry and commits no Events or command result
- **AND** the caller can refresh the Worker observation through the shared client

#### Scenario: Keep an unaffected binding valid

- **WHEN** an unrelated pane observation changes while every target binding remains current
- **THEN** that observation alone does not invalidate the command

### Requirement: Reseat a Member within a Run

An explicit reseat SHALL move the expected Member and its agent session
from its current Role to another Role in the same Run. It SHALL record
`member_reseated` in the seating plan's transaction. The server SHALL
validate the final seating for unique sessions and Roles and an occupied
coordinator Role. It SHALL reject a reseat of a Member with open Assignments.

#### Scenario: Move a seated session within a confirmed plan

- **WHEN** an authorized Operator or coordinator Member submits a plan that reseats a Member without open Assignments into a Role made available by that plan
- **THEN** the same Member occupies only the destination Role after the plan commits
- **AND** the former Role keeps its historical attribution and a matching retry returns the original command outcome

#### Scenario: Exchange Roles in one plan

- **WHEN** a current plan explicitly exchanges two eligible Members with no open Assignments, one of whom occupies the coordinator Role
- **THEN** both moves commit together with one Member per Role and a seated coordinator
- **AND** replay restores both occupants with no intermediate authority exposed to clients

#### Scenario: Refuse a reseat that would strand work or break seating

- **WHEN** a reseat would move a Member with open Assignments, duplicate a seat or session in the final plan, or leave the coordinator Role vacant
- **THEN** the server returns `member_has_open_assignments`, `seating_plan_conflict`, or `coordinator_role_required`, respectively
- **AND** the CLI identifies the affected entry and Role and the server commits none of the plan

### Requirement: Vacate a Role

An authorized Operator or coordinator Member SHALL be able to vacate an occupied Role while the
Run is active. The command SHALL match the expected Member and SHALL reject
a request that would leave open Assignments with the outgoing Member or
leave the coordinator Role vacant. Success SHALL record
`member_unseated` and end the outgoing Member's authority for that Role.

#### Scenario: Remove a Member with resolved work

- **WHEN** an authorized Operator or coordinator Member vacates a non-coordinator Role whose expected Member has no open Assignments
- **THEN** the ledger records one `member_unseated` Event
- **AND** the Role is vacant, new Delivery attempts to the former Member for that Role stop, and closed Assignments retain their original history

#### Scenario: Refuse to leave work without an assignee

- **WHEN** the expected Member has an open Assignment
- **THEN** removal returns `member_has_open_assignments` and leaves seating and work unchanged

#### Scenario: Preserve coordinator authority

- **WHEN** a command attempts to vacate the coordinator Role
- **THEN** it returns `coordinator_role_required` without writing an Event

### Requirement: Transfer a Role and its open Assignments

An authorized Operator or coordinator Member SHALL be able to replace the expected Member with a
distinct eligible agent session in the same Role. The request SHALL name all
of the outgoing Member's open Assignments. Success SHALL atomically record
`member_transferred` followed by one explicit handover Event per named
Assignment, using the Event kind specified by the handover requirement.
The successor SHALL become the only active occupant. Ordinary seating
SHALL require a vacant Role.

#### Scenario: Transfer all open work to the successor

- **WHEN** an authorized Operator or coordinator Member transfers a Role with the exact set of open Assignments to an eligible session
- **THEN** the successor receives a new Member identity in the same Role
- **AND** the handover Events keep each Assignment's identity, earlier acknowledgments, reports, and Delivery evidence
- **AND** the successor's acknowledgment is separate from the outgoing Member's acknowledgment
- **AND** the outgoing Member loses authority and receives no new Delivery attempts for that Role

#### Scenario: Transfer the coordinator Role

- **WHEN** the active coordinator moves the coordinator Role to an eligible session
- **THEN** the Event batch records the outgoing coordinator as the actor for that request
- **AND** the server records any handovers as `assignment_handed_over` with the outgoing coordinator
- **AND** the successor obtains coordinator authority when the batch commits

#### Scenario: Record an Operator's explicit handovers

- **WHEN** an Operator transfers a Role with open Assignments
- **THEN** the server records `assignment_handed_over_by_operator` with that Operator, the Assignment, and the successor
- **AND** replay preserves the same handover semantics and earlier Member attribution

#### Scenario: Seat into an occupied Role

- **WHEN** an ordinary seating command targets an occupied Role
- **THEN** the server returns `role_occupant_changed` and directs the coordinator to use an explicit transfer

#### Scenario: Reject a stale transfer

- **WHEN** the expected occupant or approved set of Assignments differs from current state
- **THEN** the server returns `role_occupant_changed` or `handover_set_changed`, respectively
- **AND** the previous seating and Assignment state remain intact

#### Scenario: Reject an ineligible session

- **WHEN** the destination session is unavailable, is the outgoing Member's session, or is already seated in the Run
- **THEN** the server returns `target_session_ineligible` and leaves the Role and Assignments unchanged

### Requirement: End a Run without abandoning work

An authorized Operator or current coordinator Member SHALL be able to end
an active Run after its Assignments are closed and no unresolved Delivery
input admission remains. The prerequisite checks SHALL serialize with changes to
Assignments and admission of Delivery input. Ending a Run SHALL record
`run_ended` and close lifecycle writes for that Run.

#### Scenario: Reject Run end with open Assignments

- **WHEN** an authorized caller attempts ordinary Run end while any Assignment is open
- **THEN** the server returns `run_has_open_assignments` and records no terminal Event
- **AND** the CLI reports exit status 5 and marks the unchanged request as unsafe to retry

#### Scenario: Defer Run end while Delivery input is unresolved

- **WHEN** ordinary Run end encounters an unresolved Delivery input admission
- **THEN** the server returns `delivery_input_unresolved` with the affected Delivery ID and records no terminal Event
- **AND** the CLI reports exit status 5 and marks the unchanged request as unsafe to retry
- **AND** it does not submit or cancel input on behalf of the caller

#### Scenario: Preserve history after ending

- **WHEN** an authorized Operator or coordinator Member ends a Run with no outstanding work
- **THEN** the Ledger records one `run_ended` Event with the authenticated actor in its envelope and retains history for authorized reads
- **AND** new seating, handover, Assignment, and report commands for the ended Run return `run_ended`
- **AND** no new Deliveries are dispatched and earlier evidence remains attributable to its original identities

### Requirement: Activate and replay versioned Event kinds

Each new Event kind SHALL start at `schema_version = 1`. The deployment
registry SHALL enable writes of a new kind once every active server
advertises read support. Existing Events SHALL retain their codecs and
bytes. Replay SHALL reject unsupported kinds or versions and incomplete
command batches.

#### Scenario: Activate new Event writes during a rolling update

- **WHEN** every active server advertises read support for a new Event kind
- **THEN** the registry automatically enables that kind for writes
- **AND** admission prevents incompatible readers from serving the deployment

#### Scenario: Leave a new kind inactive until all servers can read it

- **WHEN** an active server has not advertised support for the new kind
- **THEN** an operation that requires that kind returns `ledger_event_kind_unavailable` without adding Events
- **AND** operations using active Event kinds can still proceed

#### Scenario: Rebuild a Run containing old and new Event kinds

- **WHEN** a compatible server replays the ordered history
- **THEN** it restores the committed seating, Assignments, Delivery history, and terminal Run state
- **AND** old Events retain their original bytes and historical meanings

### Requirement: Preserve Event actor provenance

New Events that record an actor SHALL use tagged provenance in the Event
envelope. The `operator` variant SHALL carry `operator_id`. The `member`
variant SHALL carry the authenticated coordinator's Member, Role, and
agent session identifiers.

#### Scenario: Preserve the acting identity when seating changes

- **WHEN** an authorized Operator or coordinator Member applies a seating plan
- **THEN** the batch and its new seating Events record the same actor in their envelopes, determined before any seat changes
- **AND** each new seat uses `member_seated_with_actor`, with the actor in its own envelope
- **AND** replay preserves historical `member_seated` Events in their original representation

### Requirement: Preserve command outcomes across retries

The server SHALL save each command's Events and sequence-range outcome in
one transaction. An authorized matching retry SHALL return its original
outcome without new Events or deliveries. The server SHALL return
`ledger_command_conflict` if the same command ID is used for different
intent.

#### Scenario: Retry a successful command after restart

- **WHEN** a client loses the response to a committed removal, transfer, or Run end and retries with the same command ID and intent
- **THEN** an authorized client receives the original Event sequences and result as of that command
- **AND** a later seating, handover, or Run end does not change the original result

#### Scenario: Prevent a rejected command from leaving partial work

- **WHEN** any Event or the outcome fails to persist during transfer
- **THEN** the server commits neither the seating replacement nor any handover from that attempt
- **AND** the failed attempt claims no command outcome

#### Scenario: Retry as the same Member in the same Role from a verified session

- **WHEN** a retry authenticates the same Member and Role from a different verified session and all command inputs are unchanged
- **THEN** the server returns the saved result and preserves the original Event actor
- **AND** a different Member or Role does not match the original command intent

### Requirement: Report lifecycle failures with stable codes

The CLI SHALL report these failure classifications with their exit status,
retry safety, and a concrete next command in terminal and JSON output.
Retry safety here refers to repeating the failed invocation without first
changing the input or resolving a prerequisite.

#### Scenario: Classify a disallowed lifecycle command

- **WHEN** a caller with neither required authority attempts a new start, seating change, or Run end
- **THEN** the CLI writes `run_actor_required` to standard error, exits with status 6, and supplies an actionable next command
- **AND** the server leaves the recorded state unchanged

#### Scenario: Report a lifecycle state conflict

- **WHEN** removal, transfer, seating plan, or Run end fails a state prerequisite
- **THEN** the CLI reports the corresponding stable code from the operation, exits with status 5, and marks the invocation as unsafe to retry unchanged

#### Scenario: Report a command ID conflict or unavailable Event kind

- **WHEN** the server rejects a conflicting command ID or cannot write an Event kind that is inactive
- **THEN** the CLI reports `ledger_command_conflict` or `ledger_event_kind_unavailable`, respectively, exits with status 5, and marks retry without intervention as unsafe


### Requirement: Demonstrate delivery recovery on one host in v0.0.2

The v0.0.2 acceptance Run SHALL use one host with a server, Worker, and
actual coordinator and Member terminal panes. It SHALL demonstrate native
Claude Code and Codex delivery across a server restart. If no native route is available and the host cannot guarantee the expected
session, the Delivery SHALL be visibly deferred with the route reason and
the coordinator SHALL be notified.

#### Scenario: Resume each native path after a missing server Receipt

- **WHEN** the server restarts after Worker handoff with Claude Code or Codex and before the final Receipt is recorded at the server
- **THEN** reconnect recovers the original Delivery identity and evidence for the same Run and Assignment
- **AND** the target terminal pane receives the Assignment exactly once

#### Scenario: Recover a locally accepted hook Receipt after a Worker restart

- **GIVEN** the Worker has validated and durably acknowledged a hook Receipt for its configured server origin and enrolled Node
- **WHEN** the Worker or server restarts before the server confirms the Receipt, or the current ledger reader temporarily forbids recording it
- **THEN** the Worker retains and retries the original Receipt with the same Delivery ID, command ID, and evidence after the prerequisite clears
- **AND** replay cannot grant input admission, send native input again, or create a duplicate Receipt Event
- **AND** a temporary reader refusal does not prevent independent Receipt processing or Worker heartbeats

#### Scenario: A hook cannot confirm local acceptance

- **WHEN** a valid framed observation cannot be acknowledged by the local Worker
- **THEN** the hook reports the affected Delivery ID and failure without failing the prompt
- **AND** the failure supplies no authority to repeat native input

#### Scenario: Defer delivery on a host without a session guarantee

- **WHEN** no native route is available and the host path cannot guarantee the expected agent session
- **THEN** the server records a visible deferred Delivery with the path and reason
- **AND** it notifies the coordinator without injecting text into the pane

### Requirement: Fence Delivery input at closure and handover

A Worker SHALL obtain a durable one-time admission for the offered Delivery,
bound session, and current connection generation before attempting native
input. The server SHALL serialize admission with Assignment closure, Assignment
handover, and Run termination. An unresolved admission SHALL block these
transitions until validated evidence arrives or the input outcome is recorded
as unknown after the lease and grace period.

#### Scenario: Closure wins before admission

- **GIVEN** an offered Delivery awaiting input admission
- **WHEN** its Assignment closes or its Run ends before admission
- **THEN** the server rejects admission and the Worker does not call the native adapter

#### Scenario: Input admission wins before a handover

- **GIVEN** an Assignment has an unresolved Delivery input admission
- **WHEN** a coordinator or Operator attempts to hand over that Assignment
- **THEN** the server returns `delivery_input_unresolved`
- **AND** the seating and Assignment ownership remain in their previous state

#### Scenario: Closure identifies the unresolved input

- **WHEN** an unresolved admission blocks a Run or Assignment closure
- **THEN** the typed rejection detail identifies one unresolved Delivery,
  or supplies the earliest retry time for Task close with a current Result

#### Scenario: Close a Task with a current Result and expired input

- **WHEN** the input lease and grace period have elapsed
- **THEN** a coordinator can record the unknown input outcome through ordinary Task close

#### Scenario: The wall clock advances before the monotonic wait finishes

- **GIVEN** the server has observed a durable input admission
- **WHEN** the wall-clock deadline passes before the monotonic lease and grace period elapse
- **THEN** the server rejects abandonment until both deadlines have passed

#### Scenario: The server first observes an admission after a restart

- **GIVEN** the server has no monotonic observation for the saved admission
- **WHEN** the Operator attempts to abandon it
- **THEN** the server waits the full recorded period from its first observation of that admission

#### Scenario: An unresolved admission blocks a command

- **WHEN** the Server refuses abandonment while the input reservation or grace period is still active
- **THEN** the CLI explains the wait, reports the remaining seconds, and supplies the exact abandon-input command to run again
- **AND** if cancellation or seat removal is blocked by unresolved input, the CLI identifies the Delivery and explains when to record an unknown outcome if a Receipt still cannot be confirmed
- **AND** the CLI SHALL preserve the original command's rejection and authority, and the Server SHALL check the same persisted and monotonic deadlines before any abandonment

#### Scenario: A Worker resumes after its input permit expires

- **GIVEN** a Worker received a one-time input permit
- **WHEN** the host resumes after the permit elapsed during suspend
- **THEN** the Worker does not call the native adapter and can report definite non-submission

#### Scenario: A native write resumes after its input permit expires

- **WHEN** a native socket, stdio, or WebSocket input write or flush resumes
- **THEN** the Worker SHALL verify the same input permit against the suspend-aware deadline before writing again
- **AND** expiry SHALL close the connection without appending the rest of the frame
- **AND** the Worker SHALL report definitive non-submission only when no input bytes were written
- **AND** a partial write SHALL leave the original admission unresolved for read-only reconciliation

#### Scenario: An admission commits before its reply is available

- **WHEN** a committed input admission is visible before the Begin reply completes
- **THEN** the Server SHALL already have its monotonic observation
- **AND** an earlier rolled-back admission SHALL NOT determine the lifetime of a later permit

#### Scenario: A late receipt follows an unknown outcome

- **GIVEN** the Operator recorded an unknown outcome after the admission expired, and the Run ended
- **WHEN** a Worker submits valid receipt evidence
- **THEN** the server records and marks the evidence as received after termination
- **AND** the Operator and authenticated final coordinator can read that evidence without reopening the Run

### Requirement: Demonstrate the Phase 1 lifecycle across three Nodes

The Phase 1 acceptance Run SHALL use a single SQLite-backed server and
three Nodes on the same Tailscale tailnet.

#### Scenario: Complete a Run with cross-Node Delivery and recovery

- **WHEN** one x86-64 Linux Node and two Arm64 macOS Nodes register their Workers with the same server
- **AND** an authorized client validates a TOML Formation and starts one Run
- **THEN** the ledger contains a resource report for each Worker handshake
- **AND** at least one Member is seated in an existing Herdr session on each Node, with a Member in the coordinator Role and Members using both Claude Code and Codex
- **AND** a coordinator delivers an Assignment across Nodes, receives a report, and closes the Assignment
- **AND** a second authorized client sees the same lifecycle history and can retrieve the recorded report
- **AND** separate server and Worker restart trials preserve Delivery identity and recorded evidence and demonstrate the recovery cases below

#### Scenario: Recover an in-flight Delivery from recorded evidence

- **WHEN** the server or Worker reconnects after a restart while a Delivery is in flight
- **THEN** it preserves the original Delivery identity and recorded evidence
- **AND** it completes handoff once if prior evidence proves no input occurred
- **AND** it reconciles a confirmed handoff without resubmitting
- **AND** it exposes an unconfirmed outcome without additional input if input may have occurred and the evidence is inconclusive
