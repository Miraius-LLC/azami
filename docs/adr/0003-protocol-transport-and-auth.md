# 0003 — Protocol, transport, and authentication

## Context

A central azami server serves clients and Workers across multiple computers.
Each Worker runs on a Node.
Remote access over a private network is a first-class use case. The server
and workers can be replaced while assignments and deliveries are in flight.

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
Protobuf schema changes are additive only.

The current server advertises protocol version 1 as both its minimum and
maximum. The shared client validates the negotiated version and checks the
capabilities required by the operation.

A Worker that negotiates `worker.observations` sends an initial pane
snapshot and then ordered updates through `WorkerService.ReportObservations`.
Each report carries the Worker connection generation and its sequence
number. The server rejects reports from retired generations and can ask
for a fresh snapshot when it cannot apply updates in sequence.

### Authentication and remote access

`azami setup` issues separate bearer tokens for clients and workers. The
server stores only token hashes and compares them in constant time. On any
non-loopback address, the server requires TLS and refuses to start without
authentication.

Client token storage defaults to Auto. It uses the keyring when available
and otherwise writes a file with mode `0600` atomically. Non-interactive
clients read tokens from `AZAMI_TOKEN` or standard input. Command-line
arguments never carry tokens. Long-running workers use the file. Wrap
secrets in a redacting type to keep them out of logs.

When selecting a listen address, `azami setup` lists the Tailscale address
first if it detects one via `tailscale ip` or the `100.64.0.0/10` range.
A tailnet listener meets the same TLS requirement using the certificate
Tailscale issues for its MagicDNS name via `tailscale cert`. Outside Tailscale,
the operator supplies the certificate. Clients and workers enroll through
revocable pairing links that bundle the server address and a scoped token.

### Rolling replacement

Rolling replacement is the normal update path for the server and workers.
Replacing either requires no global drain. Work state stays in the ledger,
workers reconnect and reconcile interrupted deliveries, and the handshake
handles version skew within the supported range. Replacing the server with
assignments and deliveries in flight must preserve that work without losses
or duplicates.

## Alternatives

- **Native gRPC with tonic.** It also provides typed Protobuf RPCs and
  streaming. Connect provides the unary and server-streaming calls azami needs
  on the axum HTTP server without requiring the native gRPC transport.
- **WebSocket for all traffic.** A single bidirectional channel could carry
  both deliveries and commands. It would need application-level conventions
  for request correlation, errors, and streaming. Connect already defines
  unary calls and server streams for these two paths.
- **JSON-RPC.** It provides a simple request and response envelope. A
  Protobuf schema and its generated Rust types provide a shared typed
  contract, and Connect defines the server stream used for deliveries.

## Open questions

- Which receipts and ledger entries are exchanged during delivery reconciliation?
- What are the pairing-link format, expiry, and revocation semantics?
