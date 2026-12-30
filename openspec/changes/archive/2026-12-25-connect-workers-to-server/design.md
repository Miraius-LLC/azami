# Design

## Context

The server owns Run decisions, the Ledger, and the client-facing view. A Worker
runs on a Node and owns local observation, repository access, and delivery
execution. The server already defines a handshake, a delivery stream, and a
receipt operation. Use generated bindings and the shared client for those
operations. Keep host I/O behind the bundled provider in `plugins/herdr`,
configuration in `azami-config`, and Formation rules in the domain and
application layers. [Layout and boundaries](../../../../docs/adr/0002-layout-and-boundaries.md) · [Transport](../../../../docs/adr/0003-protocol-transport-and-auth.md) · [Delivery and state](../../../../docs/adr/0004-delivery-and-state.md)

## Goals / Non-Goals

**Goals**

- Connect one paired Worker to the central service and preserve its Node
  identity across restart and compatible replacement.
- Give clients and the seating transaction one server view of observations.
- Attribute revision-pinned reads to the Worker that supplied their evidence.

**Non-Goals**

- Independent re-verification of repository evidence, repository writes,
  external plugin protocol, credential custody for agent providers, or
  continuous API availability through every infrastructure failure.

## Decisions

### Pairing and the stream

The Operator grants Worker enrollment and revokes Worker registrations. The coordinator Member and other Members
use registered Workers within their existing permissions. Run command
authorization belongs to `establish-formation-run-lifecycle`.

Use a revocable Worker-scoped enrollment input bound to a canonical server
origin and to the enrollment scope. The link has a short lifetime resolved
from server deployment settings. The server consumes a link once when it
successfully enrolls the Worker. Attempts to reuse a consumed, expired, or
revoked link fail with a typed next action. Complete authenticated pairing and version negotiation before replacing
a saved credential. The server assigns or confirms a stable Node identity and
derives it on later requests from the authenticated Worker binding. Node
names and claimed capabilities are descriptive. They confer no permissions.
Save the Worker credential through the protected persistence already owned
by shared configuration. Use TLS and authentication for remote connections.
Reject a wrong origin, scope or revoked credential and return a typed next
action. Credential material stays out of argv, configuration exports and logs.

Enrollment saves the credential before persisting the server origin.
If origin persistence fails, `azami worker recover SERVER` authenticates
with the stored Worker credential for that origin and saves the origin.
The recovery handshake consumes no enrollment input and opens no new
Worker connection generation.

Negotiate the highest common protocol version and advertised capabilities.
Report capabilities and available resources as part of the Worker handshake.
Use the existing outbound Connect server stream for delivery offers, and
unary operations for observations, heartbeats and receipts. Route correlated
repository read requests over the Worker connection and return their results
through unary operations. Add wire fields and operations additively. Gate new
operations on advertised support.

Give each accepted connection a server-issued generation for the Node. A
replacement fences the older connection. Lease expiry or fencing invalidates
its current observations while preserving durable work and evidence. Use the
shared client's bounded setup and unary deadlines. The Worker owns stream
lifetime and bounded, jittered reconnect backoff. Incompatible peers and
revoked pairings need Operator action. A transient failure resumes with the
same Node binding.

The Worker emits a JSON information event to standard error when an established
connection is lost, when reconnect attempt numbers are powers of two, and when
a new Delivery subscription opens. The elapsed outage uses a monotonic clock
and spans failed reconnect attempts. Event timestamps use Unix milliseconds.
Records carry fixed failure codes and retry timing without addresses or
credentials. A launcher can capture standard error in the usual way.

### Issue short-lived Member credentials

The server resolves the current seat for the requested Run and Member
and checks its Node against the authenticated Worker and its binding
against the current observation. The local Worker verifies the expected
pane-to-session binding against a fresh provider snapshot. Before issuing
an opaque Member credential, the server checks that the authorized seat
and observation still match. The server binds the credential to that
Node, Run, Member and session and uses the short lifetime resolved from
server deployment settings. A missing or changed binding prevents issuance.

The server verifies expiry and current binding before accepting the
Member identity for lifecycle authorization. Worker scope alone carries
no Member authority. Keep credential values out of Events, plugin
settings and logs.

In the v0.0.2 single-host deployment, the Worker and the Member CLI run
under the same OS user and can read the same owner-only credential store.
The CLI performs the exchange in-process with the Worker credential held
in memory. It reads the active connection generation and opaque binding revision
before rechecking the local binding. The server rejects the exchange if
either value changes before issuance. The server also checks that the Run
snapshot and Worker registration are still current at issuance, using the
ledger's write boundary. A short-lived, single-use proof ties the preparation
to the exact Member binding. An IPC call to a Worker running as the same user
would leave access to the shared store unchanged. If a deployment runs the
Worker under a separate OS user, consider authenticated local IPC with the
Worker credential kept exclusively in the Worker's account.

The Worker renews credentials for the same binding automatically. After a
Member token is rejected, the Worker verifies the intended pane and
session again before requesting a replacement. The server rechecks the
binding before issuing the replacement. The caller can then reconnect
and inspect Run state. Recovery neither replays the failed command nor
switches actors.
[Server client credential recovery](../2026-12-29-add-server-client/design.md)

`establish-formation-run-lifecycle` owns command authorization for the Operator and the
current coordinator Member, the Run start and end Events, and actor
provenance. Use the Operator definition in [the context glossary](../../../../CONTEXT.md). `add-message-delivery` owns the record
of Member guidance message keys and named arguments. The `azami-i18n`
change owns the catalog and Worker-side rendering.

### One observation path

The Worker provider subscribes to the host's structured pane and agent
session observations, starts from a snapshot, and consumes changes in order.
A subscription gap forces a new snapshot. The Worker reports a full snapshot
for a new generation, followed by ordered updates through the server API.
Duplicate updates for the same generation and sequence are idempotent. A
gap invalidates the affected view until a full refresh. The server validates
the Node binding and projects pane identity, session identity, activity,
freshness and provenance. Missing evidence is unavailable. Lost continuity
or an expired lease makes retained evidence stale. Session-specific quota
stops require runtime evidence tied to that session. Account telemetry is
context. Observations establish neither authorization nor a Delivery Receipt.

The server projection tracks an opaque revision for each pane binding.
With continuity intact, activity or label changes preserve the revision
when the pane still binds to the same session. Session replacement or
restoration after loss of continuity supplies a new revision. The shared
client's `ReadPickerView` contract exposes a revision only for current
bindings, with Node-scoped pane identity and freshness. Workers send
observation reports to the server projection. Serving the picker view from
the live server remains pending.
The picker and Run lifecycle contracts own command preconditions. The
provider checks the live binding again at input submission under the
host services contract.
[Server client observation boundary](../2026-12-29-add-server-client/design.md)

### Repository evidence

A registered Worker with a current seat in an active Run may read that
Run's repository for the duration of that seating. The server resolves the
repository and seat from the Run and compares the seat's Node with the
authenticated Worker. An Operator can exclude a repository across the
deployment. The exclusion set starts empty, so seating requires no
separate repository grant. The server keeps this rule in its authorization
policy outside the Event and wire schemas.

Use a typed operation, a correlation ID, a full requested commit ID and
repository-relative file paths or two explicit commit IDs for an ancestry
query. The Worker resolves the authorized checkout through its local
registration. Read immutable Git objects at those revisions, including
Formation definitions, referenced guidance and policy at the recorded base.
For blobs, return the resolved commit ID, path, Git blob object ID and
SHA-256 of the exact bytes, along with those bytes. Verify the declared
digest against the payload before accepting it. An ancestry query returns
the two resolved commit IDs and its result. A missing Git object or
unavailable history produces unavailable evidence. It does not prove that
two commits are unrelated.

Validate logical paths and enforce request size, response size and operation
deadlines. Reject traversal and working-tree fallbacks. Exclude symlink and
submodule traversal from blob reads. Accept evidence only from the Worker
authorized for the correlated request and record repository, resolved
revision, operation, result and Worker/Node provenance. Keep content in the
authorized content boundary and use a content reference from durable
decisions. Repeated delivery of the same response preserves one evidence
record. A conflicting response for the same request is rejected.

A matching digest checks the transmitted bytes. The server records a Worker
attestation about repository state. Independent checkout or cryptographic
verification that the evidence belongs to the requested tree is deferred.
ADR 0008 owns the integration policy, including which ancestry evidence
qualifies as an Integration outcome. The Worker supplies the attributed
ancestry result.

### Public plugin host services

`extend-plugin-host-services` owns the public `azami-plugin` contract for
observation subscriptions, conditional sends, non-secret settings, and
SemVer. It follows AgentDefinition and precedes this change. The Worker
uses those services, resolves settings through `azami-config`, and keeps
credentials outside the plugin interface.
[Public plugin boundary](../../../../docs/adr/0006-plugins.md)

Use the [host services contract](../../../specs/plugin-host-services/spec.md)
for the submission operation and evidence, and the
[Message Delivery route conditions](../2026-12-27-add-message-delivery/specs/message-delivery/spec.md#requirement-select-a-verified-handoff-route)
for route order and eligibility. For v0.0.2, acceptance exercises the
Claude Code and Codex native routes. If no eligible route can hand off, the Worker
reports the deferral and its reason to the server so the coordinator can
see it even when delivery to the original target is unavailable.

### Recovery across restart and replacement

Keep work and accepted receipts in the Ledger. A transport disconnect does
not stop local agent or Git work. Reconnect, establish a new observation
snapshot, and resume the stream after loading durable state. Keep Delivery
and Receipt command identities stable. Reuse the original command ID when
retrying recorded evidence. Reconcile an interrupted or possibly submitted
delivery with read-only evidence. An absent receipt alone gives no authority
to repeat input. A new send is permitted only after definitive evidence of
no prior submission and validation of the current target under the message
delivery contract. Preserve an unresolved outcome when evidence is unavailable.

Use compatible schema expansion and wire overlap during replacement. An old
and new binary in the supported overlap must be able to use the durable
state during the replacement. Defer incompatible changes until the old
processes are retired. No-stop means the Run and local work survive and
resume without a global drain. A brief server API interruption is allowed.
[Storage compatibility](../../../../docs/adr/0005-storage-and-speed.md) · [Acceptance scope](../../../../docs/adr/0007-phase-1-scope-and-central-server.md)

After a live subscription has renewed its lease, its next disconnect can
schedule one earlier, jittered reconnect probe. The probe's transport work
ends by the ordinary first retry deadline. A failed probe retains the
ordinary first retry deadline and subsequent backoff. Startup and connections
that have not renewed use the ordinary schedule.

After an established stream is lost, reconnect logs sample attempts at
powers of two. Each successful reconnection resets the attempt counter.
In a repeated loss/recovery cycle of two seconds, the loss, first
attempt, and recovery would produce about 90 lines a minute. This is a
rate estimate for that cycle, with no measured log volume. An initial
unreachable Server does not meet the established-stream condition.
Keep the existing events and consider a multi-outage fixture and a
distinct first-connection diagnostic before changing the sampling policy.
See the [Worker stream loop](../../../../apps/worker/src/connection.rs).

### Configuration and performance

Resolve the five Worker settings in the
[shared settings registry](../2026-12-30-add-shared-config/keys.md). Use
`worker.heartbeat_interval_ms`, `server.worker_lease_timeout_ms`,
`worker.reconnect_initial_delay_ms`, `worker.reconnect_max_delay_ms`, and
`server.repository_read_max_bytes` with the types, defaults and
deployment-only sources defined there. Pairing origin and the logical unary
deadline use shared client settings. Message Delivery owns the delivery
deadline and route policy. Credentials use protected storage.

`add-shared-config` owns `shipping.automatic` and its server and local
lock semantics. The ADR 0008 change owns Candidate acceptance and review
policy. The Worker reads revision-pinned policy and reports evidence.

Reject an inverted backoff range and an effective heartbeat interval at or
above the server's lease window. Negotiate or validate that relationship at
connection setup. Use the shared logical request deadline for repository
reads. Bound path count and encoded request size at the protocol boundary.

Use the following provisional p95 budgets on a controlled single-host
fixture with one paired Worker and a warm server. These are planning
targets and do not describe measured performance.

| Path | Boundaries | Budget |
| --- | --- | --- |
| Worker connect | Start handshake to registered stream ready, excluding first-time enrollment | 250 ms |
| Observation | Worker accepts a structured pane event to an updated server projection visible to a client | 250 ms |
| Repository read | Authorized request to recorded response for a warm local checkout and a 64 KiB blob | 500 ms |
| Delivery | Worker receives offer to adapter outcome, and server accepts dispatch to a persisted available Receipt | 100 ms for Worker overhead excluding host I/O, 500 ms for server-local elapsed time on a responsive fixture |
| Reconnect | Server ready again to Worker stream restored and fresh snapshot visible | 3 s |

The [Worker connection measurements](../2026-12-28-measure-formation-workflow/tasks.md#3-measure-worker-connections-and-projections)
define how to evaluate these targets. Keep deterministic correctness
cases in CI.

## Risks / Trade-offs

Observations can become stale between confirmation and action. The server
checks seating preconditions against its own current projection, and the
provider enforces an expected session when sending. A network partition can
leave delivery uncertain. Reconciliation retains that fact and protects
against repeated input. Repository evidence relies on the paired Worker.
Retaining provenance allows that trust decision to be audited.

### Herdr activity reconciliation

Keep one lifecycle subscription through pane creation, changes and removal.
Treat events as invalidations and reconcile with a stable snapshot before
publishing updates. A snapshot invalidated by concurrent events is discarded.
The existing attempt cap and read budget bound the retry work. On lost
continuity the Worker reconnects and bootstraps from a new subscription and
snapshot. Snapshot-only seat checks stop after the initial stable snapshot.

Reconcile after five seconds without a successful snapshot using a separate
local socket. A persistent status-only change on a healthy provider is
observed within the five-second interval plus the two-second read budget.
Server receipt additionally depends on Worker scheduling and report transport.
The [30-pane experiment](../../../../docs/experiments/herdr/observation-snapshot-cadence.md)
records the interval decision. Only differences become reports to the Server.
The reported receive time describes the last report for the pane. A quiet, unchanged pane
can retain an old receive time. The service status probe verifies an independent
initial subscription and snapshot and cannot detect an old running projection.
