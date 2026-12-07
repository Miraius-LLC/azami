## Boundaries

`azami-client` wraps the generated types and Connect stubs in
[`azami-protocol`](../../../packages/protocol) and takes a resolved
endpoint and redacting credential from `azami-config`. Its public API
uses protocol types or client-owned transport types. The library has no
Formation domain logic, Herdr integration, storage access, or UI
dependencies. The transport implementation stays private.

CLI, Worker, and MCP use the library directly. The Worker hosts the
client for Herdr through operations supplied by the public
`azami-plugin` contract. Herdr retains its sole workspace dependency
on that contract. Any host operation added to that public contract
follows its compatibility policy. Configuration does not depend on the client. The client-to-config edge
and required host wiring belong in the implementation update to
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md) and the
[workspace rules](../../../xtask/src/main.rs).

## Connection and credentials

Treat the configured URL as the API origin. Use verified TLS for HTTPS and
allow plain HTTP only for an explicitly configured loopback IP address.
Reject credentials embedded in the URL and redirects. Construct
authorization metadata at the request boundary from the redacting token.
`azami-config` owns resolution, secure persistence, and credential
precedence. CLI and Worker keep the input sources and storage behavior
specified in [ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md).
Changes to stored credentials require a new resolved configuration and
a new authenticated session.

Send the generated handshake first on each new logical connection,
including after reconnect. The initial v0.0.2 client supports wire range
`[1, 1]`. Check the server's selected version against the highest common
version and gate optional RPC behavior on advertised capabilities.
The binary release version and ledger payload version do not determine
wire compatibility. A readiness or metrics endpoint cannot establish
protocol compatibility or credential scope.

## Deadlines and retries

Use a finite caller-visible deadline for a logical unary call, including
any handshake, backoff, and retry. Start with a ten-second default and
allow callers to choose another finite budget. Permit one automatic retry
after a short delay for a transient failure when enough budget remains.
Stream connection setup uses a finite deadline. The lifetime of an
established Worker stream is managed by the Worker, which also owns
reconciliation and its reconnect schedule.

Create a mutation's command ID before its first attempt and preserve its
intent and authenticated actor across retries. The client can resend it
only when the authenticated server advertises or the negotiated contract
guarantees idempotency for the operation on that deployment. The presence
of a command ID field alone does not establish that guarantee. Retry safety
can remain true when the automatic retry budget is exhausted, provided the
caller retains and reuses the same command. Keep recovery state with the
caller. The server owns the ledger and the committed result described in
[`persist-run-ledger`](../persist-run-ledger/specs/run-ledger/spec.md).

## Failures and enrollment

Return typed client failures for configuration, transport, timeout,
authentication, compatibility, and server rejections. Preserve a
recognized server code and use a typed unknown-code case for forward
compatibility. Carry retry safety and a semantic next action such as
reconfigure, enroll, update, retry the same operation, or inspect its
outcome. The server and client keep these values language-neutral.
The CLI maps them to its failure report and exit status. Other callers
select and localize the presentation of the same classification. Keep
the existing CLI codes and exit statuses for their established meanings.
Map a transport deadline to `client_deadline_exceeded` and a transient
connection failure to `client_unavailable`. A deadline for a call that
may have committed retains an uncertain outcome and is distinct from the
existing `timeout` for work items. Propagate known server codes unchanged.
Use the same mapping for CLI and MCP and extend the shared failure table
with the exit statuses during implementation.

Map endpoint or credential failures to `azami setup`, and an incompatible
version to `azami update`. For retry-safe calls, offer the caller's retry
command only when it can reuse the original identity. For uncertain calls,
offer an inspection command for the affected resource when available.
Use caller-owned command templates for guidance. A handshake
`next_command` value is an advisory hint and is never executed.

Keep enrollment as a small client module. It accepts a protected pairing
input and the requested Client or Worker scope, verifies the endpoint,
and uses the typed enrollment flow on the server. The server owns
issuance, expiry, revocation, and scope validation. The caller chooses
the input surface, and `azami-config` stores the credential confirmed by the server
after successful enrollment. Keep the wire format and cryptographic
details with the enrollment contract. Extract the client module later
if enrollment grows into a separate capability.
