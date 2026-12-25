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

#### Scenario: Observe an established Worker connection recovering

- **WHEN** an established Worker connection is lost
- **THEN** the Worker emits an information record with a timestamp and safe reason code
- **AND** it records selected reconnect attempts without logging every backoff cycle
- **AND** once a replacement Delivery subscription opens it records the outage duration
- **AND** these records omit addresses and credentials

#### Scenario: Reject invalid enrollment or connection

- **WHEN** pairing or connection fails origin, scope, revocation or protocol checks
- **THEN** the Worker gets a typed next action and retains any previously saved valid credential
- **AND** the server admits no Worker stream for the failed connection

### Requirement: Issue Member tokens for verified local bindings

The local Worker SHALL verify the live pane-to-session binding before
requesting a short-lived Member token. The server SHALL match the
authenticated Worker's Node and verified binding to the current seat and
observation before issuing an opaque token scoped to that Node, Run,
Member and session. The server SHALL verify the token's validity, expiry
and current binding before using it to identify the Member. Run command
authorization and actor provenance belong to the Run lifecycle contract.

#### Scenario: Issue a token for a verified session

- **WHEN** the local Worker verifies the requested Member's pane and live session binding
- **THEN** the server issues a short-lived token scoped to that exact binding after matching the authenticated Worker, current seating and observation

#### Scenario: Refuse an unverified binding

- **WHEN** the pane is absent, the session has changed, or the Worker cannot confirm its identity
- **THEN** the server issues no Member token for that binding

#### Scenario: Reject a token after the binding changes

- **WHEN** a request presents an expired token or a token for a replaced session
- **THEN** the server rejects the credential before applying a command

#### Scenario: Recover a rejected Member token

- **WHEN** the caller returns to the Worker after its Member token is rejected
- **THEN** the Worker re-verifies the same Member's pane and session binding before requesting a replacement from the server
- **AND** the server rechecks the binding before issuing the replacement
- **AND** the recovery neither replays the failed command nor changes the actor

### Requirement: Serve one revisioned view of Worker observations

The Worker SHALL report structured host observations as a snapshot
followed by ordered updates. The server SHALL validate the source and
mark discontinuous or expired observations stale. Its projection SHALL
identify panes within their Node and expose opaque binding revisions
only for current pane-to-session bindings. The picker reads this
projection through the shared client.

#### Scenario: Rebuild the view after a gap

- **WHEN** the provider or server detects lost observation continuity or the Worker lease expires
- **THEN** retained observations are stale, absent observations are unavailable, and a current full snapshot restores continuity
- **AND** a replay from an older connection cannot replace a current binding

#### Scenario: Preserve the revision of an unaffected binding

- **WHEN** observation continuity is intact and an update leaves a pane bound to the same session
- **THEN** the projection retains the revision of the unchanged pane-to-session binding

#### Scenario: Reconcile Herdr after pane lifecycle changes

- **WHEN** a Herdr pane appears, changes, or disappears
- **THEN** the provider checks a fresh snapshot using the existing lifecycle subscription and reports differences
- **AND** the provider discards a snapshot invalidated during the read and bounds retries before reporting lost continuity

#### Scenario: Reconcile without an event

- **WHEN** five seconds pass without a successful snapshot while the Herdr subscription is active
- **THEN** the provider checks its view against a fresh snapshot within a two-second read budget, including when pane activity changed without a lifecycle event
- **AND** the Worker reports differences without retransmitting unchanged observations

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
- **THEN** the Delivery remains visibly deferred with the route reason and no terminal input is submitted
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
