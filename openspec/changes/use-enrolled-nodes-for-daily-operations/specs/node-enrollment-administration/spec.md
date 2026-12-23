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

Recorded Operator Messages SHALL remain readable.

#### Scenario: The coordinator sends to other coordinators

- **WHEN** the current verified coordinator uses `message write --all`
- **THEN** the existing member-scoped announcement is recorded and delivered under its original recipient rules

#### Scenario: The deployment-wide announcement is absent

- **WHEN** a peer submits the former Operator announcement intent
- **THEN** the Server provides no route that records a Message for that intent

### Requirement: Remove privileged Operator coordinator rebind

The CLI and shared Formation entry SHALL remove Operator coordinator
rebind, including preview and Command ID lookup. The Server SHALL keep
verified same-seat reconnect through `member move MEMBER` under its existing continuity proof and
authorization checks. The Ledger SHALL preserve recorded placement and
delivery evidence.

#### Scenario: Reconnect an explicitly selected Member in the same window

- **WHEN** a verified Worker proves continuity for the named Member's original seat and confirms that the original conversation has ended
- **THEN** `member move MEMBER` preserves that Member, work, and delivery fences
- **AND** a different Member ID cannot select or inspect the recorded move

#### Scenario: The original coordinator seat cannot be proved

- **WHEN** a caller loses the original seat and continuity cannot be established
- **THEN** the CLI explains the failed continuity check and directs the caller to `member move` when a current replacement window is available
- **AND** the reconnect attempt transfers no placement or delivery authority

### Requirement: Move a coordinator to the current enrolled window

`member move MEMBER --team TEAM` SHALL verify the caller as the
current destination, require evidence that the original session has ended,
and recheck the credential, observations, and original placement at the
Ledger writer. The move SHALL preserve the Member, Role, work, and delivery
fences. The Command ID SHALL permit read-only lookup for the same caller.
The move SHALL take one invocation without a preview or confirmation code.

#### Scenario: The original session has ended

- **WHEN** a registered Node requests the move from its verified current window and a current source observation establishes that the old session ended
- **THEN** the writer moves the coordinator to the caller's window

#### Scenario: A move has stale or insufficient proof

- **WHEN** the original session is still observed or its end cannot be established, the Member is not the coordinator, or the destination is unavailable, occupied, or no longer current
- **THEN** the Server records no change in placement

### Requirement: Move another Member by pane ID

A seated coordinator SHALL be able to move another Member in one invocation
using `member move MEMBER PANE --team TEAM`. The destination
SHALL be a verified pane on the Member's original Node. `bind` and `rebind`
SHALL use the same command and argument rules.

#### Scenario: An explicitly selected pane is eligible

- **WHEN** a seated coordinator names another Member and an eligible destination pane
- **THEN** the Server records the move without issuing a preview or confirmation code
- **AND** a lookup by the original Command ID and pane is read-only

### Requirement: Move Members between Roles in one batch

`member move MEMBER --role ROLE` SHALL pair each positional Member with
the corresponding destination Role. Repeated `--role` values SHALL match
the number of Members. Azami SHALL validate and apply one atomic plan and
preserve the existing rejection for Members with unfinished Tasks. The
former `--move` spelling SHALL be rejected.

#### Scenario: Swap two occupied Roles

- **WHEN** a coordinator moves two Members with finished work to each other's Roles
- **THEN** the Ledger records one seating plan and preserves both Member and conversation identities
- **AND** a refused entry leaves both Roles unchanged

### Requirement: Use Member move for CLI seat recovery

Azami SHALL expose same-window reconnect and managed fresh launch under
`member move`. The former top-level Member verbs SHALL be rejected.

#### Scenario: Retire the previous recovery verbs

- **WHEN** a caller invokes `member reconnect` or `member restart`
- **THEN** the CLI refuses the command before contacting the Worker or Server
- **AND** on macOS and Linux, `member move MEMBER --fresh` uses the managed fresh-conversation path
