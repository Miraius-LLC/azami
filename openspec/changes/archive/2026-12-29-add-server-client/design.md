## Boundaries

`azami-client` wraps the generated types and Connect stubs in
[`azami-protocol`](../../../../packages/protocol) and takes a resolved
endpoint, call budget, and redacting credential from the caller. Its public API
uses protocol types or client-owned transport types. The library has no
Formation domain logic, Herdr integration, storage access, or UI
dependencies. The transport implementation stays private. The Worker and
Herdr integration own agent-specific behavior. As AgentDefinition and
agent adapters are introduced, keep them at that boundary. The shared
client has no agent-specific branching or adapter selection.

Use the terms in [CONTEXT.md](../../../../CONTEXT.md). A Worker runs on a
Node and may reconnect independently of the Members seated in a Run.
Enrollment grants transport credentials. The Formation and Ledger
contracts govern membership, work state, and Events.

CLI and Worker use the library directly. Formation MCP operations follow
after v0.0.2 and use the same library. The Worker hosts the
client for Herdr through operations supplied by the public
`azami-plugin` contract. Herdr retains its sole workspace dependency
on that contract. Any host operation added to that public contract
follows its compatibility policy. Configuration does not depend on the
client. The Herdr picker is launched as a CLI surface. Its renderer
reads the server's view of Worker observations through the CLI's shared
client. The Worker collects Herdr observations and reports them to the
server. The picker does not open its own Herdr observation stream or read
observations through a parallel Worker host operation. The picker carries
the affected pane-to-session binding revisions from that view in its
seating plan. The picker and Run lifecycle contracts own those
preconditions and the server's freshness check. The binding revision is
distinct from the command ID and the server's ledger sequence.

The proposed client-to-config edge and host wiring belong in the implementation update to
[ADR 0002](../../../../docs/adr/0002-layout-and-boundaries.md) and the
[workspace rules](../../../../xtask/src/main.rs).

## Connection and credentials

Treat the configured URL as the API origin. Use verified TLS for HTTPS and
allow plain HTTP only when the configured host is a loopback IP literal.
Reject credentials embedded in the URL and redirects. Construct
authorization metadata at the request boundary from the redacting token.
The caller passes the resolved `server_url`, `client.unary_deadline_ms`,
and scoped redacting credential to the client. The
[shared key registry](../2026-12-30-add-shared-config/keys.md) defines the keys,
defaults, sources, and credential inputs. The
[shared configuration contract](../2026-12-30-add-shared-config/specs/shared-config/spec.md)
owns resolution and protected storage for Client and Worker credentials
by server origin and scope. A Member token arrives separately through the
calling surface from the Worker connection. The client consumes the
supplied values without inspecting configuration sources.
Changing the credential requires new resolved inputs and a new
authenticated session.

For seating, Run start, and Run end, the calling surface supplies either
the [Operator](../../../../CONTEXT.md)'s Client credential or the coordinator's short-lived Member
token, according to the Run lifecycle contract. The Worker connection
contract owns how the local Worker verifies the pane-to-session binding
and how the server accepts the resulting Member token. The client forwards
the supplied credential and preserves the actor across retries. Run
lifecycle owns operation authorization and Event attribution.

Send the generated handshake first on each new logical connection,
including after reconnect. The initial client supports wire range
`[1, 1]`. Check the server's selected version against the highest common
version and gate optional RPC behavior on advertised capabilities.
The binary release version and ledger payload version do not determine
wire compatibility. A readiness or metrics endpoint cannot establish
protocol compatibility or credential scope.

## Deadlines and retries

Use a finite caller-visible deadline for a logical unary call, including
any handshake, backoff, and retry. The `add-shared-config` key registry
owns the client settings, including the unary deadline's key, default,
and allowed sources. The client consumes the resolved finite budget for
each call. Use capped exponential backoff for transient unavailability in
Formation unary calls and client handshakes. Retry within the original
deadline when the request was provably unsent, the operation is retry-safe
and read-only, or the mutation has a negotiated idempotency guarantee.
With no override, replayable calls use 30 seconds and other calls use
10 seconds. Explicit configuration supplies one deadline for both.
Stream connection setup uses a finite deadline. The lifetime of an
established Worker stream is managed by the Worker, which also owns
reconciliation and its reconnect schedule.

The calling surface chooses a mutation's command ID before its first
attempt. The shared client forwards the supplied ID and preserves the
intent and authenticated actor across retries. After possible dispatch,
the client can resend it only when the authenticated server advertises or the negotiated contract
guarantees idempotency for the operation on that deployment. The presence
of a command ID field alone does not establish that guarantee. Retry safety
can remain true when the automatic retry budget is exhausted, provided the
caller retains and reuses the same command. For Report, wire v1 provides
this guarantee. The CLI retains the original Report request and uses the
Worker exchange to replace a rejected token only after verifying the same
origin, Run, Member, pane, and session. The Report deadline also bounds
credential refresh. A verified Worker and ledger seat can temporarily lack
a live observation during replacement. Return Unavailable at that boundary
and keep refusing credentials and seat bindings that fail authorization.
The server owns the ledger and the committed result described in
[`persist-run-ledger`](../../../specs/run-ledger/spec.md).

## Failures and enrollment

Return typed client failures for configuration, transport, timeout,
authentication, compatibility, and server rejections. Preserve a
recognized server code and use a typed unknown-code case for forward
compatibility. Carry retry safety and a semantic next action such as
reconfigure, enroll, update, retry the same operation, or inspect its
outcome. The server and client keep these values language-neutral and preserve
safe named interpolation values for
[caller-side rendering](../../../specs/localized-messages/spec.md).
The CLI maps the classification to its failure report and exit status.
Other callers select and localize the same classification. Keep
the existing CLI codes and exit statuses for their established meanings.
For a retry-safe operation, use `client_deadline_exceeded` for an expired
transport budget and `client_unavailable` for a transient connection
failure. If a mutation might have committed and resend safety is unknown,
return `client_outcome_unknown` and direct the caller to inspect its
outcome. These codes are separate from the existing work-item `timeout`.
Propagate known server codes unchanged. The CLI and future MCP operations use the same
failure classification. The CLI uses the exit statuses specified in
this change for client failures. The Run lifecycle contract owns the
CLI mapping for preserved server errors such as `ledger_command_conflict`.

Shared resolver failures retain `invalid_configuration`. Client endpoint
policy and TLS verification failures direct the caller to inspect the
resolved origin with `azami config show`. For a rejected Client or
Worker credential, direct the caller to restore enrollment with
`azami setup`. For a rejected Member token, direct the caller to the
Worker to verify the intended pane and session locally. The server
issues a fresh Member token after that verification. Once the binding
is restored, `azami run status` from that Member session
checks the current Run state. This recovery does not replay the failed
command or switch actors. An incompatible protocol directs the caller
to `azami --version`. For retry-safe calls, offer the caller's retry
command only when it can reuse the original identity. For uncertain calls,
offer an inspection command for the affected resource when available.
Use caller-owned command templates for guidance. A handshake
`next_command` value is an advisory hint and is never executed.

Keep enrollment as a small client module. The current server exchange
accepts a protected Worker pairing input and verifies the endpoint.
Operators use a configured Client token. The
[private-network pairing follow-up](../2026-12-28-trust-private-network-certificates/design.md#12-share-the-approval-flow-and-preserve-credential-scope)
owns Client-scoped enrollment. The server owns
issuance, expiry, revocation, and scope validation. The caller chooses
the input surface and persists the server-confirmed credential through
the existing protected credential store after successful enrollment.
Later calls receive it through the resolved credential input. Keep the
wire format and cryptographic details with the enrollment contract. Extract the client module later
if enrollment grows into a separate capability.

## Verification and latency

Use an isolated Connect server to test a lost response after commit,
deadline exhaustion, and reconnect. Inspect the returned result and
server-side call and commit counts. An ordinary unary call on an
established connection should send one request. A lost response on an
eligible mutation should return the original result with one commit.

Compare the wrapper with a harness calling the generated Connect stub
directly with equivalent authentication, handshake, request, and server
behavior. Measure cold connect plus handshake, warm unary round trips,
and lost-response recovery separately with a monotonic clock. Hold the
build profile, fixture, connection state, concurrency, and response
behavior fixed. Run A/A first to establish noise, then alternate baseline
and candidate. Report sample counts and p50, p95, and p99 latency in milliseconds.
Keep equivalent results and call counts as correctness gates. If an
observed difference is within the A/A variation, record it as
inconclusive. Investigate a repeatable regression outside that variation
before adopting the path.

At implementation, record the plan, revisions, conditions, and results
under [`docs/experiments/`](../../../../docs/experiments/README.md). Retain
shareable fixtures or their generation steps and distinguish unmeasured
results from observations. Record any resulting adoption decision in its
own file under `docs/experiments/decisions/`.
