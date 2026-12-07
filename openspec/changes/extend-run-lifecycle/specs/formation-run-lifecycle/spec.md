## ADDED Requirements

### Requirement: Start a Run with initial seating

The server SHALL accept initial seating with one Run start command.
It SHALL validate the Formation, the coordinator seat, and every requested
Role and session before committing the Run start, all seating Events, and
the command result in one transaction.

#### Scenario: Start with multiple Members

- **WHEN** an authorized client starts a Run with eligible sessions in distinct Roles, including the coordinator
- **THEN** the server commits one `run_started` and the associated `member_seated` Events and returns the Run and Member identifiers together
- **AND** an authorized matching retry returns the same identifiers and sequences

#### Scenario: Reject an invalid initial seat

- **WHEN** any requested seat is invalid or the coordinator seat is missing
- **THEN** the server creates no Run, seating Events, or command result
- **AND** the CLI reports `invalid_arguments` for a malformed request or `target_session_ineligible` for an unavailable session, identifying the affected entry or missing Role

### Requirement: Apply a confirmed seating plan atomically

The server SHALL accept additions, removals, transfers, and reseats for an active
Run in one command with its expected revision. It SHALL reject a stale
revision with `seating_plan_stale`. A valid plan SHALL commit all Events
and the command result together, with no partial seating or handover.

#### Scenario: Apply multiple Role changes together

- **WHEN** the coordinator applies a current plan with valid additions, removals, and transfers
- **THEN** the Ledger commits the corresponding seating, vacancy, transfer, and handover Events together
- **AND** an authorized matching retry returns the same outcome without another write, even after the Run revision advances

#### Scenario: Reject a plan when one entry fails

- **WHEN** one entry is rejected even though other entries are valid
- **THEN** the server applies no entries and saves no command result
- **AND** the CLI reports the applicable stable code, the request entry index and Role, and the affected Assignment when relevant

#### Scenario: Reject a previously confirmed revision

- **WHEN** a new plan targets a Run revision older than the latest committed lifecycle Event for that Run
- **THEN** the server returns `seating_plan_stale` and the current revision without writing any Event
- **AND** the CLI reports exit status 5 and directs the caller to refresh and confirm the plan again

### Requirement: Reseat a Member within a Run

An explicit reseat SHALL move the expected Member and its agent session
from its current Role to another Role in the same Run. It SHALL record
`member_reseated` in the seating plan's transaction. The server SHALL
validate the final seating for unique sessions and Roles and an occupied
coordinator Role. It SHALL reject a reseat of a Member with open Assignments.

#### Scenario: Move a seated session within a confirmed plan

- **WHEN** the coordinator submits a plan that reseats a Member without open Assignments into a Role made available by that plan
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

The current coordinator SHALL be able to vacate an occupied Role while the
Run is active. The command SHALL match the expected Member and SHALL reject
a request that would leave open Assignments with the outgoing Member or
leave the coordinator Role vacant. Success SHALL record
`member_unseated` and end the outgoing Member's authority for that Role.

#### Scenario: Remove a Member with resolved work

- **WHEN** the coordinator vacates a non-coordinator Role whose expected Member has no open Assignments
- **THEN** the ledger records one `member_unseated` Event
- **AND** the Role is vacant, new Delivery attempts to the former Member for that Role stop, and closed Assignments retain their original history

#### Scenario: Refuse to leave work without an assignee

- **WHEN** the expected Member has an open Assignment
- **THEN** removal returns `member_has_open_assignments` and leaves seating and work unchanged

#### Scenario: Preserve coordinator authority

- **WHEN** a command attempts to vacate the coordinator Role
- **THEN** it returns `coordinator_role_required` without writing an Event

### Requirement: Transfer a Role and its open Assignments

The current coordinator SHALL be able to replace the expected Member with a
distinct eligible agent session in the same Role. The request SHALL name all
of the outgoing Member's open Assignments. Success SHALL atomically record
`member_transferred` followed by explicit `assignment_handed_over` Events
and SHALL make the successor the only active occupant. Ordinary seating SHALL require a vacant Role.

#### Scenario: Transfer all open work to the successor

- **WHEN** the coordinator transfers a Role with the exact set of open Assignments to an eligible session
- **THEN** the successor receives a new Member identity in the same Role
- **AND** the handover Events keep each Assignment's identity, earlier acknowledgments, reports, and integration evidence
- **AND** the successor's acknowledgment is separate from the outgoing Member's acknowledgment
- **AND** the outgoing Member loses authority and receives no new Delivery attempts for that Role

#### Scenario: Transfer the coordinator Role

- **WHEN** the active coordinator moves the coordinator Role to an eligible session
- **THEN** the Event batch records the outgoing coordinator as the actor
- **AND** the successor obtains coordinator authority when the batch commits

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

### Requirement: Record candidate decisions against repository policy

The server SHALL evaluate each fixed code candidate using its repository's
policy. It SHALL record automatic acceptance when the rules pass. If any
rule is unmet, only the coordinator SHALL decide whether to accept or
decline the exception. Both decision paths SHALL record a
`candidate_decided` Event with its actor and evidence.

#### Scenario: Automatically accept a passing candidate

- **WHEN** the fixed candidate satisfies its repository's rules
- **THEN** the ledger records acceptance with the server policy evaluator as actor
- **AND** the Event preserves the checked range and policy evidence

#### Scenario: Decide an exception

- **WHEN** a candidate fails a repository rule
- **THEN** it remains pending until the coordinator accepts or declines the exception
- **AND** the decision Event identifies the coordinator and retains the rationale and failed rule

#### Scenario: Decline a candidate and request revised work

- **WHEN** the coordinator declines an exception
- **THEN** the candidate becomes terminal and is not admitted to integration
- **AND** the Assignment stays open and a revised candidate can be evaluated under a new candidate identity
- **AND** Run completion remains blocked while the Assignment is open

### Requirement: End a Run without abandoning work

The current coordinator SHALL be able to end an active Run after all
Assignments are closed and all integrations have a recorded terminal
disposition. Success SHALL record `run_ended` and close lifecycle writes
for that Run. The prerequisite check SHALL serialize with changes to
Assignments and integration admission.

#### Scenario: Defer ending while work is outstanding

- **WHEN** any Assignment is open or any integration is queued, active, blocked, or lacks a confirmed terminal disposition
- **THEN** the server returns `run_has_open_assignments` or `run_has_unresolved_integrations`, as applicable
- **AND** no Event ends the Run and no integration is canceled

#### Scenario: Preserve history after ending

- **WHEN** the coordinator ends a Run with no outstanding work
- **THEN** the ledger records one `run_ended` Event and retains history for authorized reads
- **AND** new seating, handover, Assignment, report, or integration commands for the ended Run return `run_ended`
- **AND** no new Deliveries are dispatched and earlier evidence remains attributable to its original identities

### Requirement: Replay versioned lifecycle Events

The Ledger SHALL retain the v1 format for existing Event kinds and use
frozen schema v2 payloads for new Event kinds. The server SHALL
require a persisted compatibility floor that understands v2 before
appending v2 Events. Replay SHALL apply stored Events in order and SHALL
fail on an unsupported version or an incomplete seating or transfer batch.

#### Scenario: Rebuild mixed history after restart

- **WHEN** a compatible server replays v1 and v2 Events from a Run
- **THEN** it restores the occupied or vacant Roles, handed-over Assignments, and terminal Run state
- **AND** existing v1 Events retain their original bytes and historical meanings

#### Scenario: Keep v2 changes out of a v1-only deployment

- **WHEN** the persisted compatibility floor still permits a v1-only server
- **THEN** the server returns `ledger_migration_required` for a new operation that needs v2 Events
- **AND** it appends no v2 Events and guides the operator to the explicit migration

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

### Requirement: Report lifecycle failures with stable codes

The CLI SHALL report these failure classifications with their exit status,
retry safety, and a concrete next command in terminal and JSON output.
Retry safety here refers to repeating the failed invocation without first
changing the input or resolving a prerequisite.

#### Scenario: Classify a disallowed lifecycle command

- **WHEN** a non-coordinator attempts a new removal, transfer, or Run end
- **THEN** the CLI writes `coordinator_required` to standard error, exits with status 6, and supplies an actionable next command
- **AND** the server leaves the recorded state unchanged

#### Scenario: Report a lifecycle state conflict

- **WHEN** removal, transfer, seating plan, or Run end fails a state prerequisite
- **THEN** the CLI reports the corresponding stable code from the operation, exits with status 5, and marks the invocation as unsafe to retry unchanged

#### Scenario: Report a command ID conflict or migration prerequisite

- **WHEN** the server rejects a conflicting command ID or requires a migration before a v2 write
- **THEN** the CLI reports `ledger_command_conflict` or `ledger_migration_required`, respectively, exits with status 5, and marks retry without intervention as unsafe


### Requirement: Demonstrate delivery recovery on one host in v0.0.2

The v0.0.2 acceptance Run SHALL use one host with a server, Worker, and
actual coordinator and Member terminal panes. The Member SHALL receive the
same Assignment exactly once across a server restart.

#### Scenario: Resume after dispatch with a missing server receipt

- **WHEN** the server restarts after the Worker hands off the Assignment but before the final receipt is recorded at the server
- **THEN** the reconnected server reconciles the original Delivery and its receipt for the same Run and Assignment
- **AND** the target terminal pane receives no second input for that Assignment
- **AND** the Ledger contains one Assignment and one Delivery identity for the original handoff

## MODIFIED Requirements

### Requirement: Report on an Assignment and close it

The assigned Member SHALL be able to record progress and results on an
open Assignment. The coordinator SHALL be able to read each report.
An Assignment with a code candidate SHALL close only when Git verifies
that the candidate head is an ancestor of the configured integration
ref's observed tip. Work without a code candidate SHALL close only when
the coordinator accepts the result against its recorded criteria.
Closure SHALL preserve reports, Receipts, and transition history.

#### Scenario: Report progress and a result

- **WHEN** the Member submits a progress report and later a result
- **THEN** both reports appear for the coordinator against the same Assignment
- **AND** the reports alone leave the Assignment open

#### Scenario: Confirm integration before closing code work

- **WHEN** Git confirms that the fixed candidate head is an ancestor of the configured integration ref's observed tip
- **THEN** `candidate_integration_verified` closes the Assignment in the same transaction
- **AND** the ledger preserves the candidate, ref, checked tip, verifier, and evidence

#### Scenario: Leave code work open without confirmed ancestry

- **WHEN** Git cannot confirm ancestry, even if the coordinator accepted the result, the queue reports integration, or the target contains equivalent patches
- **THEN** the server keeps the Assignment open

#### Scenario: Accept work without a code candidate

- **WHEN** the coordinator accepts the result of an Assignment without a code candidate
- **THEN** the server records closure with that coordinator as the actor
- **AND** a request to close this work from a caller without coordinator authority leaves its state and history unchanged
