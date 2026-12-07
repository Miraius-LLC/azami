## Purpose

Connect paired Workers to the central server so that it can coordinate delivery,
consume current Node observations and attribute repository evidence to its source.

## ADDED Requirements

### Requirement: Enroll and reconnect a Worker to one Node

The server SHALL enroll Workers with revocable Worker-scoped pairing bound
to the server origin. The Worker SHALL protect its saved credential and
negotiate a supported wire version and capabilities before opening its
outbound stream. The server SHALL derive Node identity from the authenticated
binding and SHALL fence superseded connections.

#### Scenario: Reconnect with the original identity

- **WHEN** an enrolled Worker reconnects to the same origin with a valid credential and a compatible protocol
- **THEN** the server resumes the same Node identity, records the Worker's handshake capabilities and resource report, and accepts one current connection generation
- **AND** a late message from the superseded connection cannot update that Node's view

#### Scenario: Reject invalid enrollment or connection

- **WHEN** pairing or connection fails origin, scope, revocation or protocol checks
- **THEN** the Worker gets a typed next action and retains any previously saved valid credential
- **AND** the server admits no Worker stream for the failed connection

### Requirement: Bind privileged Run commands to the authenticated actor

The server SHALL permit the Run's operator and its authorized coordinator
Member to start the Run, change seating and end the Run under the lifecycle
preconditions. It SHALL record the authenticated actor kind and identity
on the resulting Events. An operator uses a Client credential. The local
Worker SHALL issue a short-lived Member token only after verifying the
pane and session binding. The server SHALL validate the token and current
Member authority before accepting the command.

#### Scenario: Distinguish operator and Member commands

- **WHEN** the operator changes seating through the picker and the current coordinator Member makes a subsequent permitted lifecycle command
- **THEN** the server records the respective operator and Member as the authenticated actors

#### Scenario: Reject a credential after the binding changes

- **WHEN** a former coordinator or replaced session presents a previously valid Member token
- **THEN** the server denies the command and writes no lifecycle Event

### Requirement: Serve one revisioned view of Worker observations

The Worker SHALL obtain structured observations through the host provider
and report an initial snapshot followed by ordered updates. The server
SHALL validate their source, expose a revisioned view to clients, and mark
discontinuous or expired observations stale. The picker SHALL read this
view through the server client. The server SHALL check expected observation
revisions for affected bindings together with Run lifecycle preconditions
before committing a seating plan.

#### Scenario: Rebuild the view after a gap

- **WHEN** the provider or server detects lost observation continuity or the Worker lease expires
- **THEN** retained observations are stale, absent observations are unavailable, and a current full snapshot restores continuity
- **AND** a replay from an older connection cannot replace a current binding

#### Scenario: Refuse seating against stale evidence

- **WHEN** a client confirms a seating plan whose selected session has changed or whose affected observation is stale
- **THEN** the server returns a stale-plan outcome without writing any seating Event
- **AND** an observation change on an unrelated pane does not by itself invalidate the plan

### Requirement: Record provenance for repository reads

The server SHALL route authorized reads for registered repositories to an
eligible paired Worker. The Worker SHALL read Git objects at explicit commits.
Blob results SHALL carry the resolved commit ID, path, blob object ID,
digest and exact bytes. Ancestry results SHALL carry both resolved commit IDs
and the attributed result. The server SHALL correlate results to the
authorized request and record provenance. Independent verification of the
Worker's repository assertion is outside this contract.

#### Scenario: Read immutable repository inputs

- **WHEN** the server requests a registered repository's policy or guidance at a pinned commit
- **THEN** the Worker reads the committed object and returns the exact bytes with its identity and digest
- **AND** the server verifies the payload digest and records the Worker, Node, repository and resolved revision with the evidence

#### Scenario: Reject invalid or unavailable evidence

- **WHEN** a read attempts traversal, exceeds its bounds, refers to unavailable Git history, or returns conflicting or misattributed evidence
- **THEN** the operation returns a typed failure or unavailable result
- **AND** no working-tree content or unsupported ancestry claim substitutes for the requested evidence

### Requirement: Use scoped host services at the Worker boundary

The Worker SHALL use the public host services contract for observation,
session-conditional sending and delivery of resolved non-secret settings.
The adapter SHALL enforce the expected session at input submission, or report
the route unavailable before input. Plugin metadata and pane observations
SHALL NOT establish a Delivery Receipt.

#### Scenario: Detect a replacement after observation

- **WHEN** a pane's session changes before an offered send reaches its submission boundary
- **THEN** the provider refuses the conditional send without submitting input
- **AND** no pane handoff or agent acceptance Receipt is fabricated

#### Scenario: A Message has no safe submission route

- **WHEN** no native route is available for a pending Message and the host cannot enforce the expected session
- **THEN** the Delivery remains visibly pending with the route reason and no terminal input is submitted
- **AND** the coordinator can read a durable notice through the server

### Requirement: Keep Runs recoverable across compatible replacement

The server and Worker SHALL preserve durable work and receipt identities
across restart and compatible rolling replacement without a global drain.
The Worker SHALL reconnect with bounded backoff and reconcile possible
submission before further input. It SHALL keep unresolved evidence visible.

#### Scenario: Recover a receipt lost during server restart

- **WHEN** the Worker observes a handoff and the server restarts before the receipt response is received
- **THEN** the Worker reconnects and retries the same receipt command
- **AND** the Ledger records one receipt and the Worker submits no duplicate input

#### Scenario: Preserve uncertainty after interrupted submission

- **WHEN** a disconnect or Worker restart leaves submission possible and the evidence is incomplete
- **THEN** reconciliation reads the available evidence without submitting input
- **AND** the unresolved delivery stays visible until its outcome is established

#### Scenario: Resume work across a compatible update

- **WHEN** a compatible server replacement occurs with active work and an enrolled Worker reconnects
- **THEN** the Run, Assignments and Delivery identities survive and local agent and repository work can continue through the interruption
- **AND** the Worker restores its observation view before it supplies current seating evidence
