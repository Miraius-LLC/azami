## Purpose

Let a machine join through one approved Node registration while keeping
credential administration on the Server host.

## ADDED Requirements

### Requirement: Register an ordinary machine once

The CLI SHALL use `azami setup --server SERVER` as the single machine
registration entry. The registration requests only the Worker scope.
Plain setup SHALL display the command when registration is needed and
SHALL create no request. The CLI SHALL reject `login`, `--with-worker`,
and `worker join` and remove the former Client credential selection and
storage paths. Credential replacement SHALL require
`azami setup --server SERVER --replace`.

#### Scenario: Register and restart

- **WHEN** a new requester completes one Server-approved registration using `setup --server`
- **THEN** it can start or restart the Worker on the same Node without selecting or storing a Client credential
- **AND** plain setup displays the registration command when needed and creates no registration request
- **AND** repeating `setup --server` verifies the saved Node without requesting a new approval

### Requirement: Administer enrollment on the Server host

Approval, privileged inspection of approval state, revocation,
administrative cancellation, and recovery reset SHALL use the protected
local Server administration entry point. The public service SHALL
remove enrollment `Preview`, `Decide`, `ApprovalStatus`, and
`CancelByOperator` RPCs and remote Worker and Client revocation routes,
including the Client self-identification endpoint. Public requester
operations SHALL keep their requester-only proof and origin checks.

#### Scenario: Use the local administrator

- **WHEN** the Server administrator approves a new Node or revokes a credential
- **THEN** the existing protected local entry point performs the requested operation without an Operator credential

#### Scenario: Retire public administration addresses

- **WHEN** a remote peer calls a former public approval, approval-status, administrative cancellation, or revocation address
- **THEN** the address has no registered operation and the Ledger records no effect

#### Scenario: An approval from before the authority cutover is still incomplete

- **WHEN** a requester presents an unfinished enrollment previously approved by a remote Client
- **THEN** that request grants no credential and a fresh request requires local administrator approval
- **AND** an already active Node can use its saved credential

### Requirement: Retire deployment-wide Operator announcements

The CLI and shared Formation entry SHALL remove the deployment-wide
Operator announcement and its lookup. A seated coordinator SHALL retain
`message write --all` with its existing authorization, audience, and
Delivery rules.

The protected Server administration entry point SHALL offer
`server admin announce`. It SHALL bind a confirmed, explicit
all-coordinators audience to the reviewed placements, Message body and
Command ID. Lookup of the recorded Command ID SHALL be read-only.

#### Scenario: Announce during a deployment without a sender seat

- **WHEN** the Server administrator confirms an announcement for the reviewed coordinator seats
- **THEN** Azami records and delivers the Message through the existing Message path and reports unseated Teams as skipped
- **AND** a changed audience requires a fresh review before recording a Message

#### Scenario: The coordinator sends to other coordinators

- **WHEN** the current verified coordinator uses `message write --all`
- **THEN** the existing member-scoped announcement is recorded and delivered under its original recipient rules

#### Scenario: The deployment-wide announcement is absent

- **WHEN** a peer submits the former Operator announcement intent
- **THEN** the Server provides no route that records a Message for that intent

### Requirement: Remove privileged Operator coordinator rebind

The CLI and shared Formation entry SHALL remove Operator coordinator
rebind, including preview and Command ID lookup. The Server SHALL keep
verified same-seat reconnect under its existing continuity proof and
authorization checks. The Ledger SHALL preserve recorded placement and
delivery evidence.

#### Scenario: Reconnect the original coordinator seat

- **WHEN** the coordinator proves continuity for the original seat
- **THEN** the existing reconnect path preserves the Member, work and delivery fences

#### Scenario: The original coordinator seat cannot be proved

- **WHEN** a caller loses the original seat and continuity cannot be established
- **THEN** the CLI explains the failed continuity check and directs the caller to the protected Server administrator when the same-target recovery criteria can be met
- **AND** the reconnect attempt transfers no placement or delivery authority

### Requirement: Recover a coordinator through the protected local entry

`server admin recover-coordinator` SHALL require confirmation of the
previous placement and replacement binding for one immutable Team ID.
The writer SHALL verify the reviewed revision of a current replacement
on an active Node enrolled at the Server origin. Recovery SHALL preserve the
original Member, Role, work, and delivery fences. The original Command
ID SHALL permit read-only lookup.

#### Scenario: The previous Node is offline

- **WHEN** the Server administrator confirms the current replacement on an explicitly selected enrolled Node and pane
- **THEN** the writer moves the coordinator to that window without evidence from the previous Node

#### Scenario: A recovery request has stale or insufficient proof

- **WHEN** the request comes from a remote peer, the reviewed replacement has changed, the old session is still current, or the replacement is unavailable or occupied by another Team Member
- **THEN** the Server grants no recovery authority and records no change in placement
