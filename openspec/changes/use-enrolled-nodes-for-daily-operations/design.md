# Design

## Context

An enrolled Client maps to the deployment Operator in
`apps/server/src/workers.rs`. An enrolled Worker already authenticates by
origin and Node and uses the pinned source and current observation for
first Team creation. The Team start records its creator in
`RunStart.enrolled_create`. A seated Member uses Formation entry or the
existing verified Member connection with role-specific checks. The
unseated path currently refuses requests or points callers to Operator.

The protected `server admin` socket already supports approval,
cancellation, revocation, status, and recovery reset. The public
enrollment approval methods and Worker revocation endpoint also accept
an enrolled Client for a subset of administration. A CLI-only change
would leave that authority available to older clients.

## Goals / Non-Goals

- One approval for an ordinary Node, with the enrolled Worker credential
  retained across normal use and restarts.
- Node-scoped discovery and reads, plus the existing coordinator and
  Member command paths.
- A Server-local boundary for credential management. No remote
  administrator credential, generalized Worker-as-Operator principal, or
  change to Ledger startup and migration authority.

## Decisions

### Registration and administration

After entering the code and reviewing the request, the administrator
authorizes it by typing `y`. The protected Server still verifies the
request identity, expiry and attempt limits.
Keep the requester's existing five-second minimum wait between polls.

Use the existing Worker code enrollment and protected storage.
`azami node add SERVER` is the requester command. The caller supplies the Server address.
Plain setup shows the command and prepares local integrations. Node add
installs or updates the login service after enrollment. HTTPS transport uses the operating system’s trust roots.
Remove the Azami CA import and export commands and the dedicated trust
store from operational paths. Preserve TLS hostname and certificate
validation for registration, ordinary CLI commands and the Worker. Node show reports local
Worker status. Node delete removes the login service, the selected
local credential, and the saved origin. Other origins and logs remain.
Use `--replace` to rotate the saved credential while retaining the Node ID.
The `worker` object contains only foreground start, managed stop and restart.
Remove login, worker join, and the old administrative command names.

Use `server node list/add/delete/cancel` through the protected local socket.
List reads active Nodes and outstanding approvals without exposing secrets.
`delete --all` uses the existing backup-recovery reset.
Delete `Preview`, `Decide`,
`ApprovalStatus`, and `CancelByOperator` from the public enrollment
service, including their route handlers and generated bindings. Delete
the public Worker and Client revocation routes and the Client
self-identification endpoint. Remove their CLI commands and caller code.
The public requester operations remain `Start`, `Poll`, `Resume`,
`Complete`, and `Cancel`, scoped to Worker enrollment and its existing
proof of intent and origin. Already active Node credentials and recorded
revocations retain their effects. Pending records from retired approval paths have no decoder. Start a
fresh request and approve it through the local Server command.

### Read scope and provenance

Keep the existing verified seat route when it resolves the requested
Team. For a verified unseated window, authenticate the Worker at the
selected origin, verify the Node's live pane and session as on first
create, and authorize only the read in question. Resolve the directory,
explicit name or ID, page cursors, and status inside that authorized
scope. Apply the Node restriction before pagination or projection;
foreign Team IDs and names must look absent to this scope. Pane and
target reads in this mode show only the Node's current windows. Team
status and Member reads can show the Team's ordinary summary and roles
without disclosing other Nodes' window bindings, private Messages,
Reports, or using the Node as an acting Member.

Use `EnrolledCreate.node_id` as the persisted source of Node-scoped
Team ownership. Never infer creation from the current coordinator, a
Team name, or the first seat. For a new follow-on Team, write the creator
into the existing versioned start payload and the header's Node field,
retaining the Member actor. Validate the creator Node and pane against
the coordinator's binding inside the existing seating writer.
Reconcile previous starts with their original metadata. Previously
recorded Teams without demonstrable origin keep their seated routes and
are excluded from the unseated Node view. No historical attribution or
implicit claim is part of this change.

### Native Windows first Team creation

Use a foreground Azami-owned Codex launch in the supported Windows native
terminal path as the first coordinator. Extend the existing protected
owned-launch pipe and its Worker-side process and terminal checks to
resolve the invoking CLI to the vacant launch. The Windows Worker checks
peer image, process identity, and logon through the local caller exchange.
The installed acceptance checks verify this path from an unseated
conversation. A matching image, environment variable, pane number, or
label alone is insufficient.
Bind the local caller and launch to the current Worker generation and send
the same opaque source target and session that the Worker publishes.

Expose the exact verified target through the existing CLI target read.
The first-create path must accept that target even when the terminal
provider has no label for it. Reuse enrolled-create read, commit, and
Command ID lookup at the Server. Recheck that the caller's own target is
current and vacant at commit. The new coordinator uses the same verified
CLI route for daily management; the Member MCP tool scope stays in place.
Coordinate with the existing terminal-boundary and owned-session changes
so they share the same contract. Qualify from a native Windows CLI and
Worker over HTTPS using disposable storage, without a Unix coordinator.
Automatic delivery capability is determined by the existing provider
qualification.

For an owned Claude Code launch, treat its first startup or resume
`SessionStart` as a candidate conversation. Use the same hook parsing and
launch/conversation match as on macOS and Linux. Publish the conversation
only when the checked hook peer belongs to the current launch and the
reported conversation agrees with the current evidence for that window.
A delayed hook, an adjacent window, or an unknown conversation supplies no
new binding. Windows launch and peer verification must be qualified before
connecting this evidence to Team creation.

### Writes and seat continuity

An unseated window creates its Team through the enrolled-create
transaction with its own verified coordinator target and initial
targets from its Node. An already seated coordinator uses the existing
follow-on path. Keep explicit Team selection, role restrictions, and
writer checks for rename, close, seating changes, Task commands, and
input abandonment. Existing authorized multi-Node seating and
coordination through a seated Team remain available. That authority
comes from the seat and grants no general visibility into another
Node or Team.

Retain the existing continuation/reconnect operation with exact
placement and identity proof. Keep Member announcements with their
existing authorized recipients.

### Coordinator announcements and protected recovery

Retire the deployment-wide Operator announcement at the CLI and Server.
Remove the cross-Team broadcast destination for seated and Operator
senders. Keep explicit single-Team and Member destinations. Remove public Operator rebind
and its lookup. Keep verified same-seat reconnect and its placement and
delivery fences.

`member move MEMBER --team TEAM` moves the named coordinator to
the caller's current window. The Server derives the destination Node from
the enrolled Worker credential and verifies the window and session against
its observations. The Ledger writer rechecks the destination credential
and previous placement. It requires either current source observations
that establish the old session has ended or a durable record that the
Server administrator explicitly revoked the source Node with
`server node delete`. A missing or stale source view is insufficient.
The writer keeps the destination observation current through commit and
also pins the source observation when that observation proves the source
ended. The move preserves the Member, Role, work, delivery fences, and
gated Event version.
Read-only reconciliation uses the original `--command-id` and caller binding.

The Server-local Node inventory lists each active coordinator seat with
its Team name, immutable Team ID, and coordinator Member ID. Explicit
revocation prints the recovery command for each affected Team. The
inventory continues to show that command for a revoked Node while an
active coordinator seat remains on it. If the seat lookup fails, the
revocation remains confirmed and the CLI directs the administrator back
to the inventory.

The final coordinator can read an ended Team with `team show TEAM-ID`
from the same registered Node and conversation, even without late
Delivery Receipts. The Server verifies the final placement through the
existing read path. This lookup requires the immutable Team ID. The Team
directory and name lookup cover active Teams, and moving a seat cannot
reopen an ended Team.

A seated coordinator moves another Member using
`member move MEMBER PANE --team TEAM` and the destination
pane's current binding on the Member's original Node. Both forms move in
one invocation. They mint no confirmation code and show no preview.
`bind` and `rebind` name the same command.

### Delivery order

First make Worker-only enrollment and Node reads work with an isolated
new checkout, preserving the existing behavior of authorized seats.
Qualify the native Windows Node-only path and enrolled coordinator recovery
before shipping. Stop the Server and all Nodes before replacement, then
start the Server, Workers, and CLI at the same version. Retire the
replaced CLI forms, RPCs, wire values, and stored compatibility readers
in the same change. Check the current CLI
surface and RPC registration for those removals and confirm that calls
to those addresses have no Ledger effects. Keep current Command ID
reconciliation and the order and semantics of retained Events.

## Risks / Trade-offs

Two Nodes under the same OS or enrollment origin are still separate
registrations. Test names, IDs, cursors, and current observations against
both. A retained Operator-created Team lacks the same provenance as an
enrolled create. Preserve access from its actual seats rather than
exposing it to every Node. Windows acceptance must distinguish a missing
local caller proof, stale Worker observation, and an occupied target.
A window label is useful for display but is not authorization.
