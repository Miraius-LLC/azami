# Design

## Context

The server owns Run decisions, the Ledger, and the client-facing view. A Worker
runs on a Node and owns local observation, repository access, and delivery
execution. The server already defines a handshake, a delivery stream, and a
receipt operation. Use generated bindings and the shared client for those
operations. Keep host I/O behind the bundled provider in `plugins/herdr`,
configuration in `azami-config`, and Formation rules in the domain and
application layers. [Layout and boundaries](../../../docs/adr/0002-layout-and-boundaries.md) · [Transport](../../../docs/adr/0003-protocol-transport-and-auth.md) · [Delivery and state](../../../docs/adr/0004-delivery-and-state.md)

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

Use a revocable Worker-scoped enrollment input bound to a canonical server
origin. Complete authenticated pairing and version negotiation before replacing
a saved credential. The server assigns or confirms a stable Node identity and
derives it on later requests from the authenticated Worker binding. Node
names and claimed capabilities are descriptive. They confer no permissions.
Save the Worker credential through the protected persistence already owned
by shared configuration. Use TLS and authentication for remote connections.
Reject a wrong origin, scope or revoked credential and return a typed next
action. Credential material stays out of argv, configuration exports and logs.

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
revoked pairings need operator action. A transient failure resumes with the
same Node binding.

### Operator and Member commands

The operator is the person who owns the Run and acts through the CLI or
picker with their own Client credential. The operator and the current
coordinator Member can start the Run, change seating, and end it under the
Run lifecycle contract. For Run start, the server verifies the coordinator
against the authorized initial binding. A caller cannot acquire that
authority by claiming a Role in the request. Record the authenticated
actor kind and identity on the resulting Events. A human operator does
not need to occupy a Member seat.

A Worker issues a short-lived Member credential only after it verifies the
local pane-to-session binding. Bind the credential to the Node, Run,
Member and session. The server verifies the issuer, expiry, current binding
and permitted operation before applying a command. A displaced coordinator
or replaced session loses its former authority immediately. Worker scope
alone carries no Member authority. Token format, lifetime and bootstrap
mechanics belong to the implementation contract. Keep token values out of
Events, plugin settings and logs.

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

The picker is rendered by the CLI and reads the server projection through
the shared client. The bundled host plugin can open that UI. Its transport
to the host remains provider-side. The picker has no direct observation
subscription to the terminal host and no alternate Worker query. A confirmed
seating proposal carries the observation revision for each affected
binding, alongside the Run lifecycle preconditions for the affected seats
and open Assignments. The server checks all of these against its current
state at commit. Fenced, absent, stale or replaced bindings invalidate the
plan without a partial write. An update to an unrelated pane does not
invalidate a proposal. A conditional send still checks the live target at
submission, since an observation can lag a session replacement.

### Repository evidence

Authorize a bounded read for a registered repository on an eligible Worker.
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
The integration domain uses ancestry as the sole proof that the accepted
candidate commit is integrated in v0.0.2. Participating repositories use
fast-forward or merge-commit integration. Squash and rebase integration
belong to a later release. Keep the Worker's ancestry evidence distinct
from the server's integration decision.

### Public plugin host services

Use a separate `extend-plugin-host-services` change in the same foundation
stage. It is a prerequisite for implementing this Worker change. A single
public contract supports configuration, the picker observation path and
message delivery. Keeping its compatibility review separate gives each
consumer one interface to target. This draft specifies the dependency and
the behavior consumed by the Worker.

| Service | Contract |
| --- | --- |
| Observation subscription | Typed initial snapshot, ordered updates, and an explicit continuity-loss outcome. The provider owns host-specific capabilities and parsing. |
| Conditional send | Accept an expected session binding and the delivery deadline. Prevent input on a mismatch at submission. Return typed evidence that distinguishes rejection before submission, confirmed handoff and uncertain outcome. If the provider cannot enforce that condition, report the route unavailable before sending. |
| Settings | Supply a typed view of the resolved non-secret settings the provider needs. The Worker resolves inputs through `azami-config`. Credentials and raw configuration layers stay outside the plugin interface. |

Propose an expected-session submission precondition for the terminal host.
For v0.0.2, acceptance exercises the Claude Code and Codex native routes.
If no native route can accept the Message and the host lacks the required
precondition, preserve a visible pending Delivery with the route reason and
surface a durable notice to the coordinator. Additional delivery of that
notice is a convenience. The coordinator can see it through the server even
when the original route is unavailable.

Keep public hooks compatible with existing implementations. Use opt-in
extension surfaces or compatible defaults for previous implementations.
A required trait method or incompatible public type change needs the
appropriate breaking version increment under the crate's SemVer policy,
including its pre-1.0 version rules. Compare with the prior release using
the release compatibility check when a baseline exists. The Rust public
contract and Connect protocol have separate version histories.
[Public plugin boundary](../../../docs/adr/0006-plugins.md)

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
[Storage compatibility](../../../docs/adr/0005-storage-and-speed.md) · [Acceptance scope](../../../docs/adr/0007-phase-1-scope-and-central-server.md)

### Configuration and performance

Submit these proposed operational keys to the shared settings registry in
`add-shared-config` before implementation. That registry owns the spelling,
defaults, allowed sources, validation and provenance. Deployment settings in
this table belong to the server or Worker operator. Formation, repository
and invocation layers cannot relax them. Pairing origin and client unary
deadline reuse shared client configuration. The delivery deadline remains
owned by the message delivery change. Credentials use protected storage.

The server deployment lock governs automatic Candidate acceptance on the
server. A local settings lock governs only that operator's CLI and picker
actions. `shipping.automatic` is lockable. When enabled, a Candidate that
meets repository policy produces `candidate_accepted` and is handed to the
shipper. Otherwise the coordinator accepts each Candidate. Automatic merge
and push belong to a later setting. Repository policy determines review by
change type. The coordinator resolves cases where that policy cannot
determine the requirement. A coordinator exemption declaration carries no
authority. The config and integration changes own these policy rules.
The Worker reads revision-pinned policy and reports evidence.

| Proposed key | Type | Provisional default | Sources and policy | Owner |
| --- | --- | --- | --- | --- |
| `worker.heartbeat_interval_ms` | Positive integer, milliseconds | 5,000 | Worker deployment settings. Deployment-only. | Worker transport |
| `server.worker_lease_timeout_ms` | Positive integer, milliseconds | 20,000 | Server deployment settings. Deployment-only. | Server liveness |
| `worker.reconnect_initial_delay_ms` | Positive integer, milliseconds | 100 | Worker deployment settings. Deployment-only. | Worker transport |
| `worker.reconnect_max_delay_ms` | Positive integer, milliseconds | 2,000 | Worker deployment settings. Deployment-only. | Worker transport |
| `server.repository_read_max_bytes` | Positive integer, bytes | 1,048,576 per response | Server deployment settings. Deployment-only. | Repository read service |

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

Record p50, p95, p99, warm-up, sample counts, load, fixtures, versions,
topology and timeout counts under `docs/experiments/`. Measure stage
durations on one monotonic clock per process. Correlate cross-process
stages by operation ID and measure end-to-end on a controlled observer's
clock. Separate native and terminal routes, cold and warm runs, and
missing-receipt outcomes. Keep deterministic correctness cases in CI.
Establish repeatability before applying a wall-clock CI threshold.

## Risks / Trade-offs

Observations can become stale between confirmation and action. The server
checks seating preconditions against its own current projection, and the
provider enforces an expected session when sending. A network partition can
leave delivery uncertain. Reconciliation retains that fact and protects
against repeated input. Repository evidence relies on the paired Worker.
Retaining provenance allows that trust decision to be audited.

## Open questions

- Which principals can enroll or revoke Workers and grant repository read
  access? The authorized operator and coordinator commands are defined above.
- What pairing-link expiry and replay policy should the enrollment protocol
  expose? This draft requires revocation and origin/scope binding.
