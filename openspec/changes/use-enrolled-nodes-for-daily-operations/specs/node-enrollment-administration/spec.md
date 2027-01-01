## Purpose

Let a machine join through one approved Node registration while keeping
credential administration on the Server host.

## ADDED Requirements

### Requirement: Register an ordinary machine once

The CLI SHALL use `azami node add SERVER` as the single machine
registration entry. The registration requests only the Worker scope.
Plain setup SHALL display the command when registration is needed and
SHALL create no request. The CLI SHALL reject `login`, `--with-worker`,
and `worker join` and remove the former Client credential selection and
storage paths. Credential replacement SHALL require
`azami node add SERVER --replace`.

#### Scenario: Register and restart

- **WHEN** a new requester completes one Server-approved registration using `node add`
- **THEN** it can start or restart the Worker on the same Node without selecting or storing a Client credential
- **AND** plain setup displays the registration command when needed and creates no registration request
- **AND** repeating `node add` verifies the saved Node without requesting a new approval

#### Scenario: Reject unused local credential options

- **WHEN** a caller supplies an obsolete trust-import form, a destination to `node delete`, or supplies the retired `worker join --code` command
- **THEN** the CLI rejects the invocation before reading that file or changing local state

#### Scenario: Register with a private CA

- **WHEN** the caller uses `node add SERVER` for a valid HTTPS Server whose private CA is trusted by the operating system
- **THEN** the same enrollment command verifies TLS using the system trust roots
- **AND** an untrusted CA or mismatched certificate cannot authorize enrollment

### Requirement: Manage the local Node

`node add SERVER` SHALL enroll the Node and
configure its Worker to start at login. `node show` SHALL report local
status. `node delete` SHALL remove the local login service and the
selected Node credential in one invocation.

#### Scenario: Remove the local Node

- **WHEN** the caller runs `node delete`
- **THEN** the CLI removes the owned login service before clearing the selected credential and origin
- **AND** if service removal fails, the credential and origin remain available for a retry

#### Scenario: Stop the Worker

- **WHEN** the caller uses `worker stop` on an owned service
- **THEN** the process stops while the local service definition and enrollment remain available

### Requirement: Administer enrollment on the Server host

The `server node` commands SHALL use the protected local Server
administration entry point. The list command SHALL expose active Nodes,
revoked Nodes with coordinator seats on active Teams, those coordinator
seats, and open approval metadata. Public requester operations
SHALL keep their requester-only proof and origin checks.

#### Scenario: Find the Teams a Node coordinates

- **WHEN** the administrator lists Nodes through the local management endpoint
- **THEN** the response shows each Node's saved display name when available and the Team name, immutable run ID, and Member ID for each current coordinator seat on it

#### Scenario: Recover a coordinator after losing its Node

- **WHEN** the administrator deletes one Node and its coordinator seats can be read
- **THEN** the successful response lists the affected coordinator seats and the exact `azami member move --team RUN-ID -- MEMBER` commands to run from a new window on a Node registered with this Server

#### Scenario: The recovery guidance cannot be read

- **WHEN** the administrator deletes a Node and the Server cannot read the affected coordinator seats after committing the revocation
- **THEN** the command still confirms the revocation
- **AND** text output reports that guidance could not be read and directs the administrator to `azami server node list`
- **AND** JSON sets `coordinator_teams` to `null`, reserving an empty list for a successful read that found no affected seats

#### Scenario: Recover after losing a Node deletion response

- **WHEN** a Node has been revoked and still holds a coordinator seat for an active Team
- **THEN** the local inventory shows it as revoked and awaiting recovery and prints the same recovery command
- **AND** the revoked Node disappears from the inventory once no active coordinator seat remains on it

#### Scenario: Use the local administrator

- **WHEN** the Server administrator approves a new Node or revokes a credential
- **THEN** the existing protected local entry point performs the requested operation without an Operator credential

#### Scenario: Approve a reviewed registration once

- **WHEN** the administrator reviews the requester's origin, Node, and scope and types `y`
- **THEN** that answer authorizes the reviewed request in one step
- **AND** any other input grants no authority
- **AND** the existing expiration, attempt limits, and five-second polling floor apply

#### Scenario: Retire public administration addresses

- **WHEN** a remote peer calls the former `Preview`, `Decide`, `ApprovalStatus`, or `CancelByOperator` RPC, a remote revocation route, or the Client self-identification endpoint
- **THEN** the address has no registered operation and the Ledger records no effect

#### Scenario: An obsolete approval record is presented

- **WHEN** a requester presents an unfinished enrollment previously approved by a remote Client
- **THEN** the registry rejects the obsolete record without activating a credential, and a fresh request requires local administrator approval
- **AND** an already active Node can use its saved credential

### Requirement: Retire cross-Team announcements

The CLI and shared Formation entry SHALL remove the cross-Team broadcast
destination for every sender. Explicit single-Team and Member destinations
SHALL remain available under their existing authorization.

#### Scenario: A sender uses the retired broadcast form

- **WHEN** a caller uses `--all`, `--all-coordinators`, or the former broadcast destination on the wire
- **THEN** the request records no Message

#### Scenario: Read a Message from an earlier announcement

- **WHEN** an authorized caller reads or lists Messages recorded by an earlier announcement
- **THEN** the individual Messages remain readable under the existing authorization and retention rules

#### Scenario: Look up a retired announcement's Command ID

- **WHEN** a caller uses `message write -c` with a recorded announcement's full Command ID or a short reference that resolves to it
- **THEN** the lookup returns `message_not_found` without recording a Message

### Requirement: Remove privileged Operator coordinator rebind

The CLI and shared Formation entry SHALL remove Operator coordinator
rebind, including preview and Command ID lookup. The Server SHALL keep
verified same-seat reconnect through `member move MEMBER` under its
existing continuity proof and authorization checks. The Ledger SHALL preserve recorded placement and
delivery evidence.

#### Scenario: Reconnect an explicitly selected Member in the same window

- **WHEN** a verified Worker proves continuity for the named Member's original seat and confirms that the original conversation has ended
- **THEN** `member move MEMBER` preserves that Member, work, and delivery fences
- **AND** a different Member ID cannot select or inspect the recorded move

#### Scenario: The original coordinator seat cannot be proved

- **WHEN** a caller loses the original seat and continuity cannot be established
- **THEN** the CLI explains the failed continuity check and directs the caller to `member move MEMBER` from a current replacement window
- **AND** the reconnect attempt transfers no placement or delivery authority

### Requirement: Move a coordinator to the current enrolled window

`member move MEMBER --team TEAM` SHALL verify the caller's current window
as the destination, require evidence that the original session has ended,
and recheck the credential, observations, and original placement at the
Ledger writer. The move SHALL preserve the Member, Role, work, and delivery
fences. The original `--command-id` SHALL permit read-only lookup for the same caller.
The move SHALL take one invocation without a preview or confirmation code.

#### Scenario: The original session has ended

- **WHEN** a registered Node requests the move from its verified current window and a current source observation establishes that the old session ended
- **THEN** the writer moves the coordinator to the caller's window

#### Scenario: A move has stale or insufficient proof

- **WHEN** the original session is still observed or its end cannot be established, the Member is not the coordinator, or the destination is unavailable, occupied, or no longer current
- **THEN** the Server records no change in placement

### Requirement: Move another Member by pane name or ID

A seated coordinator SHALL be able to move another Member in one
`member move` invocation with a unique pane name or the full pane ID. The
destination SHALL be a verified pane on the Member's original Node. `bind` and `rebind`
SHALL use the same command and argument rules.

#### Scenario: An explicitly selected pane is eligible

- **WHEN** a seated coordinator names another Member and an eligible destination pane
- **THEN** the Server records the move without issuing a preview or confirmation code
- **AND** a lookup by the Member and original Command ID is read-only, and rejects a supplied pane ID that differs from the recorded destination

#### Scenario: The Member already occupies the selected pane

- **WHEN** the seat already followed its conversation to the selected pane and current Worker evidence confirms that conversation there
- **THEN** the command reports the current seat as restored and the Server adds no Ledger event
- **AND** it corrects an earlier window recorded for that seat when that window is no longer observed
- **AND** another conversation, another Member's pane, or unconfirmed evidence is still refused

### Requirement: Move Members between Roles in one batch

`member move MEMBER --role ROLE` SHALL pair each positional Member with
the corresponding destination Role. Repeated `--role` values SHALL match
the number of Members. Azami SHALL validate and apply one atomic plan and
preserve the existing rejection for Members with unfinished Tasks. The
former `--move` spelling SHALL be rejected.

#### Scenario: Swap two occupied Roles

- **WHEN** a coordinator moves two Members with finished work to each other's Roles
- **THEN** the Ledger records one seating plan and preserves both Member and conversation identities
- **AND** each moved Member receives one notice with their Team, new Role, and matching skill command
- **AND** a refused entry leaves both Roles unchanged

### Requirement: Use Member move for CLI seat recovery

Azami SHALL expose same-window reconnect and managed fresh launch under
`member move`. The former top-level Member verbs SHALL be rejected. The
CLI, Worker, and Server SHALL use terminal terminology for reconnect
messages and evidence. Local reconnect messages with retired field or
status names SHALL be rejected.

#### Scenario: Retire the previous recovery verbs

- **WHEN** a caller invokes `member reconnect` or `member restart`
- **THEN** the CLI refuses the command before contacting the Worker or Server
- **AND** on macOS and Linux, `member move MEMBER --fresh` starts a fresh conversation in a managed Claude Code terminal
