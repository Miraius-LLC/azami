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

Use the existing Worker code enrollment and protected storage. Interactive
setup needs one code exchange for an unenrolled Node. Use the same Node-only
operation for `azami login SERVER` and its compatibility spelling
`azami login SERVER --with-worker`; both resolve and reuse an existing
Worker credential for the selected origin. Do not request or save a Client
credential. Noninteractive setup keeps printing the single registration
command without starting a request. Keep `worker join --replace` as the
explicit replacement operation. Picker settings and config explain show
Node registration without resolving a Client credential.

Keep `server admin approve`, `cancel`, `revoke-worker`,
`revoke-client`, `client-status`, and `reset` on the existing
protected socket. Retire remote approval and revocation at the Server
boundary as well as their CLI entry points. Requesters retain the public
start, inspect, completion, and recovery operations for their own
enrollment attempt. Preserve completed enrollment results and recorded
revocations. At rollout, an unfinished request approved by an enrolled
Client needs fresh local approval before it can grant a credential.
Use the recorded approver when classifying such a request. Keep local
`forget` available for obsolete local credentials.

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
Team name, or the first seat. For a new follow-on Team, establish the
creator from the authenticated coordinator binding at commit and record
it with the same immutable provenance semantics. Verify how the existing
start event can carry that provenance while preserving its shape and the
recorded Member actor. If it requires a new event version or migration,
review that separately before implementation. Until that provenance
exists, a follow-on Team is available through its verified seats. Previously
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

### Local administrative announcements and coordinator recovery

Add the two exceptional operations to the existing protected
`server admin` socket, sharing the established deployment, peer UID,
origin and live instance checks. These requests authorize their own
operations only. They issue no public Operator token or generic
Ledger-write capability.

- **Deployment-wide announcement**. Use a dedicated `server admin announce`
  entry that requires an explicit all-coordinators audience and Command
  ID. Review the active coordinator recipients and any skipped unseated
  Teams before confirming the body. Reuse the existing audience and
  Message transaction and native delivery. Bind confirmation to the
  reviewed recipient placements and body. If the audience changes before
  commit, show a fresh review instead of expanding the send. A lookup by
  the original Command ID is read-only and reports the recorded outcome.
- **Recover a lost coordinator**. Use `server admin recover-coordinator`
  with one immutable Team ID and the exact replacement target. Preview the
  existing coordinator and replacement session, and bind confirmation to
  the old placement and new binding revisions. Reuse the existing owner
  rebind rules in the writer, including the same Node and target, current
  replacement and evidence that the previous session is stale. Preserve
  the Member ID, Role, Tasks, Messages and existing delivery fences.
  A changed placement or missing proof requires fresh review. Lookup by
  the original Command ID is read-only. An ordinary Node cannot request
  this administrative substitution.

### Compatibility and delivery order

First make Worker-only enrollment and Node reads work with an isolated
new checkout, preserving the existing behavior of authorized seats.
Qualify the Windows Node-only path and the two local administrative
replacements before retiring the public Operator paths and removing
ambient Client selection. At the authority cutover, the new Server
must reject old Client-only daily writes, remote approval, and
revocation without a change to the Ledger. Preserve the order and
semantics of retained Events. Verify older clients against the new
Server and new clients against the preceding Server. A peer that lacks
the new read contract must report incompatibility without falling back
to a deployment-wide credential. A staged release must state which
Server generation enforces the new administration boundary.

## Risks / Trade-offs

Two Nodes under the same OS or enrollment origin are still separate
registrations. Test names, IDs, cursors, and current observations against
both. A retained Operator-created Team lacks the same provenance as an
enrolled create. Preserve access from its actual seats rather than
exposing it to every Node. Windows acceptance must distinguish a missing
local caller proof, stale Worker observation, and an occupied target.
A window label is useful for display but is not authorization.
