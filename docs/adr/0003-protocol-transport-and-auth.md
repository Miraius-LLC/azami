# 0003 — Protocol, transport, and authentication

[ADR 0013](0013-fresh-ledger-release-cutover.md) governs the initial v0.0.3
cutover. The RPC retirement policy below governs subsequent replacements.

## Context

A central Azami server serves clients and Workers across multiple computers.
Each Worker runs on a Node.
Remote access over a private network is a first-class use case. The server
and workers can be replaced while tasks and deliveries are in flight.

## Decision

### Protocol and transport

The `.proto` files in `packages/protocol` are the source of truth for the API.
Use buffa to generate Protobuf message types and connect-rust to generate
services. Serve Connect over HTTP on axum with unary RPCs and server streaming.
Use the 0.9 minor series of buffa and connect-rust, including the
`connectrpc-build` generator. Commit the generated Rust code so a regular
build can use it directly. Regeneration uses a pinned, bundled `protoc`
and its well-known type definitions so contributors can reproduce the
bindings with Cargo alone. The workspace check regenerates into a
temporary directory and compares the output with the checked-in files.

The worker connects outbound to the server. It receives deliveries on a
Connect server stream and sends receipts and observations back via unary RPCs.
On reconnect it reconciles interrupted deliveries against the server's ledger.

### Version compatibility

The first RPC on every connection is a handshake. The
[wire schema](../../packages/protocol/proto/azami/v1/formation.proto) defines
an inclusive range of positive unsigned 32-bit protocol versions for each
peer. A successful handshake selects the highest version in the intersection.
An invalid range or empty intersection produces a typed rejection with the
next command to run. Use a new feature only when the peer advertises the
corresponding capability. Ignore unknown capability identifiers.
Add new Protobuf request shapes without breaking existing ones. Retire old
shapes in two releases as described below.

The current server advertises protocol version 1 as both its minimum and
maximum. The shared client validates the negotiated version and checks the
capabilities required by the operation.

A Worker that negotiates `worker.observations` sends an initial pane
snapshot and then ordered updates through `WorkerService.ReportObservations`.
Each report carries the Worker connection generation and its sequence
number. The server rejects reports from retired generations and can ask
for a fresh snapshot when it cannot apply updates in sequence.

### RPC and request retirement

In release N, move the CLI to the new RPC or request shape and keep the
old one callable on the Server. Once the Server, Worker, and every CLI
have upgraded to N, remove the old RPC or shape in release N+1. The
Server accepts its own CLI release and the immediately preceding one.
That is the full CLI compatibility window.

The v0.0.3 code-enrollment cutover is a one-time exception. As required by
[ADR 0013](0013-fresh-ledger-release-cutover.md), start with a fresh Ledger
and matching Server, Worker, and CLI builds. Retire legacy Worker pairing
and static Client and Worker authentication, manual Operator token input and
environment selection, legacy rebind targets and their result matching,
and ordinary API use of bootstrap credentials in that release. Keep the
prior Ledger, matching binaries, effective configuration and origin,
credential and pending stores, and service wiring together. Use that
set for access to prior data or rollback. Subsequent retirements follow
the normal consecutive-release policy above.

During replacement, the Server can be upgraded before the CLI. Removing
the old Message RPC in the same release that switched the CLI caused
`client_protocol_incompatible` on about half of Message writes over
roughly 70 seconds.

### Authentication and remote access

The server stores only token hashes and compares them in constant time.
Non-loopback listeners require TLS and authentication. This applies on a
tailnet as well, where a Tailscale certificate can supply the TLS identity.
See [server remote access](../operations/server.md#remote-access) for the
current deployment instructions and [credential storage](../configuration.md#keep-credentials-separate)
for Client and Worker credential handling.

In v0.0.2, an Operator issues one-time Worker pairing input with
`azami worker pairing`. A Worker enrolls with `azami worker join`, and the
Operator can revoke a Worker registration with `azami worker revoke`.
If enrollment saved the Worker credential but could not save the origin,
follow the [Worker recovery instructions](../conventions/cli.md#setup-and-remote-access).
The [Worker connection contract](../../openspec/changes/connect-workers-to-server/specs/worker-connection/spec.md)
defines issuance, expiry, redemption, and revocation. Interactive
`azami setup`, automatic Tailscale address selection, and Client pairing
are planned. The design selects a detected Tailscale address first in setup
and uses scoped credentials for enrollment.

<a id="rolling-replacement"></a>

### Server and Worker replacement

Workers reconnect to the same server origin and negotiate the supported
protocol version again. The handshake handles version skew within the
supported range. See
[Delivery and Report recovery](0004-delivery-and-state.md#updates-and-leases)
for the work that can resume after reconnecting and
[server deployment](../operations/server.md#database-and-startup) for
replacement and readiness instructions.

## Alternatives

- **Native gRPC with tonic.** It also provides typed Protobuf RPCs and
  streaming. Connect provides the unary and server-streaming calls Azami needs
  on the axum HTTP server without requiring the native gRPC transport.
- **WebSocket for all traffic.** A single bidirectional channel could carry
  both deliveries and commands. It would need application-level conventions
  for request correlation, errors, and streaming. Connect already defines
  unary calls and server streams for these two paths.
- **JSON-RPC.** It provides a simple request and response envelope. A
  Protobuf schema and its generated Rust types provide a shared typed
  contract, and Connect defines the server stream used for deliveries.

## Open questions

- What pairing input and revocation semantics should the future Client
  enrollment flow use? The Worker contract defines these for Worker pairing.

### Binding-scoped Member discovery

`WorkerService.DiscoverMemberSeats` is an additive, read-only RPC gated by
`worker.member_identity`. It accepts locally verified pane/session evidence;
Node identity comes exclusively from the enrolled Worker bearer. It returns
all active Team/Member/Role matches plus the connection generation and opaque
binding revision. It neither opens a Worker connection nor issues credentials.
Existing messages and stored Event versions are unchanged.

The application/storage read rechecks the Worker credential and reads current
occupants under the existing ledger writer fence, excluding ended Teams. The
server compares the live observation generation and binding revision before
and after that read. Changed, stale or unavailable bindings reject the entire
result, including otherwise empty results. Reads are complete or fail; they
never silently truncate matches. Both SQLite and PostgreSQL use this contract
without a schema migration or persistent index.

The invoking surface pins the configured origin and uniquely observed local
pane/session, uses the existing Worker credential store, and verifies that
same local binding again after discovery. The selector must match a unique
live provider observation and the authenticated Node's server binding. This
verifies the selected binding, not the originating process. The OS user able
to access the Worker credential and provider is trusted: selecting another
real pane on that Node can return its seats. Same-user impersonation and
isolation between agents sharing that user are outside this boundary.
One caller deadline bounds discovery and local rechecks.
Clients reject peers without the capability as `client_protocol_incompatible`
without sending the new RPC. Failures never fall back to Operator credentials.
Discovery is point-in-time information, not authority: subsequent Member
commands still perform normal preparation, local verification, credential
exchange and current-seat authorization. The CLI exposes this read through
[`azami member show`](../member-current.md), with explicit per-seat next
commands and no automatic actor selection.
