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

Use the existing Worker code enrollment and protected storage.
`azami setup --server SERVER` is the single requester command. A first-time
user can start registration in one invocation on Unix or Windows with no
role selection. Plain setup and `setup --yes` show the registration command
when needed and apply local integrations. After approval, run plain setup
to install any deferred Worker service. Use `azami setup --server SERVER
--replace` to rotate the saved credential and keep the existing Node.
Remove `login`, `--with-worker`, `worker join`, Client credential loading
and saving, and guidance that requests a Client credential. Picker
settings and config explain report Node registration.

Keep `server admin approve`, `cancel`, `revoke-worker`, and `reset` on
the existing protected socket. They control admission and revocation of
Nodes for the running deployment. Delete `Preview`, `Decide`,
`ApprovalStatus`, and `CancelByOperator` from the public enrollment
service, including their route handlers and generated bindings. Delete
the public Worker and Client revocation routes and the Client
self-identification endpoint. Remove their CLI commands and caller code.
The public requester operations remain `Start`, `Poll`, `Resume`,
`Complete`, and `Cancel`, scoped to Worker enrollment and its existing
proof of intent and origin. Already active Node credentials and recorded
revocations retain their effects. Use the administrator's local approval
for a fresh request when a previous Client-approved request was unfinished
at rollout.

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
resolve the invoking CLI to the vacant launch. The current Windows
Worker already checks peer image and process identity; the CLI Caller
exchange in `owned_mcp.rs` and `owned_worker.rs` is Unix-only. A matching
image, environment variable, pane number, or label alone is insufficient.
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

### Protected local announcements and coordinator recovery

Retire the deployment-wide Operator announcement at the CLI and Server.
Keep the seated coordinator's existing `message write --all` with the
same recipient rules and Message delivery. Remove public Operator rebind
and its lookup. Keep verified same-seat reconnect and its placement and
delivery fences.

Use the existing protected `server admin` socket for both exceptional
operations. Apply its peer UID, deployment, origin, and running instance
checks and give each request only the authority for its operation.

- `server admin announce` reviews the explicit all-coordinators audience
  and skips Teams without a coordinator seat. This works when the sender
  has no Team seat. Bind confirmation to the reviewed recipients, their
  placements, the body, and a Command ID. If the audience changes before
  commit, require a fresh review. Reuse the ordinary Message transaction
  and native delivery. The original Command ID permits read-only lookup.
- `server admin recover-coordinator` reviews one immutable Team ID, the
  previous coordinator placement, and an exact current replacement. The
  administrator can explicitly select another enrolled Node and pane even
  when the old machine is offline. Bind confirmation to both placements,
  require a current destination, and reject an old binding that is still
  current. Record this explicit recovery in a gated Event version so an
  older reader cannot accept a placement on a different Node. The new
  version is eligible for activation at reader registration. Retain the
  Member, Role, work and delivery fences. The replacement can read earlier
  Messages and Tasks, including deliveries whose input outcome is still
  unknown. Changes in placement or
  insufficient evidence require a fresh review. The original Command ID
  permits read-only lookup.

### Delivery order

First make Worker-only enrollment and Node reads work with an isolated
new checkout, preserving the existing behavior of authorized seats.
Qualify the native Windows Node-only path and both protected admin
entries before shipping. Release the
Server, Worker, and CLI at the same version. Update ADR 0003 and the
release instructions to reflect the same-version requirement. Remove old CLI commands,
options, aliases, hidden commands, credential readers, protocol routes,
and dispatch branches reserved for earlier builds. Check the current CLI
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
