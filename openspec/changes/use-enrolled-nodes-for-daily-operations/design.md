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

Use the existing Worker code enrollment and protected storage. Make
`azami login SERVER` take the Worker-only path as the ordinary entry.
Route the previous `login --with-worker` spelling to the same path
during transition. Keep `worker join --replace` for an intentional
replacement. An already enrolled Worker needs no new approval. Setup
offers registration only for a missing or explicitly replaced Worker.
Change Picker settings and config explain to show Node registration
without requiring an enrolled Client.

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

A Team created through enrolled first-create already has a persisted
Node ID. Never infer creation from the current coordinator, a Team name,
or the first seat. For new follow-on creation, use the authenticated
coordinator binding at commit to retain immutable creation provenance.
Check whether the existing start event envelope can carry it and be
queried without changing an old event. If a versioned event or migration
is needed, review that separately before implementation. Previously
recorded Teams without demonstrable origin keep their seated routes and
are excluded from the unseated Node view. No historical attribution or
implicit claim is part of this change.

### Writes and recovery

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
placement and identity proof. A missing coordinator, where continuity
cannot be established, needs a separately approved Team-specific
recovery path before retiring the existing Operator rebind route. Do
not substitute authority for any window on the same Node. Keep Member
announcements with their existing authorized recipients. Retire
deployment-wide Operator announcements unless an explicitly approved
Server-local replacement is required.

### Compatibility and delivery order

First make Worker-only enrollment and Node reads work with an isolated
new checkout, preserving the existing behavior of authorized seats.
Remove the retired flags and ambient Client selection only as the
supported routes are covered. At the authority cutover, the new Server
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
exposing it to every Node. Qualify the currently supported Windows
terminal path separately from Unix paths. Unavailable observation
should remain diagnosable without claiming a native path has been
qualified on a platform where the existing local proof is unavailable.
