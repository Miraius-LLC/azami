## ADDED Requirements

### Requirement: Use one shared central server client

The CLI, Worker, and Herdr host operations SHALL use the shared
`azami-client` transport. The library SHALL use the checked-in Connect
bindings from `azami-protocol`. Herdr SHALL access server operations
through its public plugin host contract. Formation MCP operations are
deferred until after v0.0.2 and will use the same client.

#### Scenario: Invoke an operation through the Herdr host

- **WHEN** Herdr requests a central server operation
- **THEN** the host calls the shared client through the public plugin contract
- **AND** the plugin has no direct dependency on the client, Formation, or storage

### Requirement: Read picker observations through the shared client

The CLI-hosted Herdr picker SHALL read the server's view of Worker
observations through `azami-client`. It SHALL use that view as its
observation source and forward the affected pane-to-session binding
revisions in seating plans, as defined by the picker and Run lifecycle
contracts. A binding revision is an observation precondition supplied by
the server. The client SHALL leave ledger sequencing to the server.

#### Scenario: Reject a seating plan based on stale observations

- **WHEN** the picker submits a seating plan with a binding revision from the displayed observation
- **AND** the affected binding has changed on the server
- **THEN** the server rejects the stale plan without applying it
- **AND** the picker can refresh the server view through the same client

### Requirement: Connect with protected configuration

The caller SHALL pass the resolved API origin and a scoped bearer
credential to the client. The client SHALL verify TLS trust and hostname
for HTTPS, allow plain HTTP only for a configured loopback IP literal,
and reject URL credentials and redirects. It SHALL hold credentials in
a redacting type and omit credential-bearing inputs from logs and errors.

#### Scenario: Connect over HTTP to a configured loopback IP literal

- **WHEN** the configured HTTP origin has a loopback IP literal as its host
- **THEN** the client can connect without TLS

#### Scenario: Reject an insecure connection

- **WHEN** the configured HTTP host is not a loopback IP literal or HTTPS TLS validation fails
- **THEN** the client sends no token and reports `client_endpoint_rejected` for the HTTP policy failure or `client_tls_failed` for HTTPS verification failure
- **AND** the CLI exits with status 10 or 11 respectively and marks retry as unsafe

#### Scenario: Reject a loopback hostname over HTTP

- **WHEN** a configured HTTP hostname resolves to a loopback IP address
- **THEN** the client returns a typed connection failure without sending the token

#### Scenario: Authenticate with a resolved token

- **WHEN** a call uses valid resolved client or Worker settings
- **THEN** the client sends the scoped token as bearer authorization
- **AND** the token is absent from logs and failure output

### Requirement: Accept resolved client settings and credentials

The client SHALL accept the resolved `server_url` and
`client.unary_deadline_ms`. Callers SHALL obtain Client and Worker
credentials through the shared configuration resolver and SHALL supply
Member tokens separately through the Worker connection contract.
The client SHALL leave precedence and file access to the resolver.

#### Scenario: Connect using settings resolved by shared configuration

- **WHEN** a caller passes the resolved settings and a protected credential resolved from explicitly requested standard input
- **THEN** the client uses the resolved endpoint and deadline without reading configuration sources
- **AND** the token is handled as a protected credential

### Requirement: Preserve the actor for Run control commands

For seating, Run start, and Run end commands, the client SHALL forward
the authorized caller's credential as supplied by the calling surface:
the Operator's Client credential or the coordinator's short-lived Member
token. The Worker connection contract owns issuance and verification of
Member tokens. The Run lifecycle contract owns authorization for each
operation and attribution in the resulting Event.

#### Scenario: Submit a seating plan as the Run operator

- **WHEN** the operator submits a seating plan in the picker with their own Client credential
- **THEN** the client sends that credential
- **AND** the server records the operator as the actor when it applies the plan

#### Scenario: End a Run as its current coordinator

- **WHEN** the current coordinator submits an end command with a valid Member token for its seat
- **THEN** the client sends the Member token
- **AND** the server records that Member as the actor when it ends the Run

#### Scenario: Refuse a Member action after the session binding changes

- **WHEN** a Worker cannot verify the pane-to-session binding for a Member requesting a token
- **THEN** the server does not issue a Member token for that unverified binding
- **AND** the calling surface does not submit the command with another actor's credential

### Requirement: Negotiate a compatible protocol

The client SHALL perform a handshake before other operational RPCs on
each new connection. The initial client SHALL advertise the inclusive
wire range `[1, 1]` and verify that the selected version is the highest
version in the overlap. The client SHALL call optional operations only
when advertised and SHALL ignore unknown capabilities.

#### Scenario: Reconnect after server replacement

- **WHEN** a client reconnects to a server supporting wire version 1
- **THEN** it negotiates version 1 before sending another operational call

#### Scenario: Receive a command hint during negotiation

- **WHEN** the server supplies a handshake `next_command` hint
- **THEN** the client treats it as advisory and does not execute it

#### Scenario: Reject incompatible or invalid version information

- **WHEN** the peer offers no common version or sends invalid negotiation data
- **THEN** the client returns `client_protocol_incompatible` with retry safety false and update guidance
- **AND** it does not attempt an operational call

### Requirement: Bound call time and automatic retries

The client SHALL use one deadline for setup and retries, with the budget
resolved by `azami-config`. Formation unary calls and client handshakes
SHALL retry transient unavailability with bounded exponential backoff within
that deadline. Replays are limited to provably unsent requests, retry-safe
reads, and mutations with a negotiated idempotency guarantee. When the
setting is omitted, calls eligible for replay use 30 seconds and other
calls use 10 seconds.

#### Scenario: Exhaust the deadline for a retry-safe call

- **WHEN** the deadline expires before an otherwise safe retry can complete
- **THEN** the client returns `client_deadline_exceeded` with retry safety true
- **AND** its retry guidance preserves the original command ID for a mutation

### Requirement: Preserve command identity on retry

A caller SHALL choose the command ID before submitting a mutation.
The client SHALL forward that ID unchanged. After possible dispatch, it SHALL retry a mutation only
when the negotiated server contract guarantees idempotency for that
operation. A retry SHALL use the original intent and authenticated actor
against the same deployment.

#### Scenario: Recover an eligible mutation after a lost response

- **WHEN** an idempotent mutation commits and its response is lost
- **THEN** the retry sends the original command ID and intent unchanged
- **AND** the server returns its recorded result without applying the command again

#### Scenario: Recover initial Member preparation during server replacement

- **WHEN** Report starts while the server or its Worker observation is temporarily unavailable
- **THEN** the shared client retries Member preparation and sends the original Report with the same command ID
- **AND** the CLI verifies the original binding each time it prepares a Member credential
- **AND** the shared client applies one deadline and stage-specific retry policies to preparation, submission, and recovery

#### Scenario: Recover a Report after server replacement

- **WHEN** a wire v1 Report with a command ID loses its response
- **THEN** the client retries the original Report against the same deployment within its original deadline
- **AND** if the Member token is rejected, the CLI verifies the original local pane and session through the Worker's credential exchange before submitting the same Report
- **AND** the server returns transient unavailability while the authorized Worker has no current observation, so the CLI can wait for recovery within the same deadline
- **AND** if the Report was already committed, the server returns its existing report ID without adding a second event or body

#### Scenario: Retry a Report after its recovery deadline

- **WHEN** automatic recovery of a Report with a command ID expires or leaves the outcome unknown
- **THEN** the CLI marks retry as safe and returns the Report command with the original command ID and arguments
- **AND** the diagnostic instructs the caller to supply the original Report body on standard input without exposing that body

#### Scenario: Stop after a deadline without a retry guarantee

- **WHEN** a mutation may have reached the server before its deadline
  and the server does not guarantee idempotency
- **THEN** the client reports `client_outcome_unknown` with an uncertain outcome
- **AND** retry safety is false and the next action is to inspect the outcome

### Requirement: Keep failure codes stable and presentation local

The client SHALL return typed failure codes, retry safety, and semantic
next actions. It SHALL preserve supported server codes and handle unknown
codes without assuming they are safe to retry. The client SHALL preserve
safe named interpolation values for recognized server errors. Callers SHALL
render language-neutral errors using their resolved language and use the shared failure convention for command guidance and,
where applicable, process status.

#### Scenario: Receive an unrecognized failure code

- **WHEN** a newer server returns a failure code unknown to the client
- **THEN** the client returns `client_server_error_unknown` with retry safety false
- **AND** the caller renders a safe fallback without raw server text

### Requirement: Define shared CLI failure mappings

The CLI SHALL preserve existing failure classifications and add these rows.

| Code | Exit status | Retry safe | Next action |
| --- | ---: | --- | --- |
| `client_deadline_exceeded` | 7 | Yes | Retry with the original ID for a mutation. |
| `client_unavailable` | 8 | Yes | Retry with the original ID for a mutation. |
| `client_outcome_unknown` | 9 | No | Inspect the outcome before taking another action. |

#### Scenario: Report a transient connection failure before dispatch

- **WHEN** a retry-safe operation ends with a transient connection failure before dispatch and the deadline has not expired
- **THEN** the CLI reports `client_unavailable`, marks retry as safe, and exits with status 8

#### Scenario: Lose the response to a mutation without a resend guarantee

- **WHEN** a transient transport failure leaves a mutation outcome unknown
- **AND** the negotiated contract does not guarantee idempotency
- **THEN** the client returns `client_outcome_unknown` and the next action is to inspect

#### Scenario: Report a command identity conflict

- **WHEN** the server rejects a different intent submitted with an existing command ID
- **THEN** the client preserves `ledger_command_conflict` with retry safety false
- **AND** the CLI uses the Run lifecycle failure mapping and directs the
  caller to inspect the recorded outcome before trying a corrected submission

### Requirement: Classify rejected connections

The CLI SHALL classify rejected endpoints, TLS verification failures, and
rejected authentication as follows.

| Code | Exit | Retry safe | Next command |
| --- | ---: | --- | --- |
| `client_endpoint_rejected` | 10 | No | `azami config explain` |
| `client_tls_failed` | 11 | No | `azami config explain` |
| `client_authentication_failed` | 12 | No | `azami setup` |

#### Scenario: Receive a rejected Client or Worker credential

- **WHEN** the server rejects a supplied Client or Worker credential as invalid or expired
- **THEN** the client reports `client_authentication_failed` without echoing the credential
- **AND** the CLI exits with status 12 and directs the caller to restore enrollment with `azami setup`

### Requirement: Recover a rejected Member token through the Worker

The client SHALL classify rejected Member tokens separately from rejected
enrollment credentials.

| Code | Exit | Retry safe | Next command |
| --- | ---: | --- | --- |
| `client_member_credential_rejected` | 15 | No | `azami run status` from the intended Member session after restoring its Worker binding |

#### Scenario: Receive a rejected Member token without applicable automatic recovery

- **WHEN** the server rejects the supplied Member token as invalid or expired and automatic Report recovery does not apply
- **THEN** the client reports `client_member_credential_rejected` without exposing the token or replaying the command
- **AND** the CLI exits with status 15 and directs the caller to the Worker for binding verification before the server issues a fresh Member token
- **AND** the caller uses no other actor's credential to recover the Member operation

### Requirement: Classify compatibility and unknown server failures

The CLI SHALL classify incompatible protocol responses and unknown server
codes as follows.

| Code | Exit | Retry safe | Next command |
| --- | ---: | --- | --- |
| `client_protocol_incompatible` | 13 | No | `azami --version` |
| `client_server_error_unknown` | 14 | No | `azami --version` |

#### Scenario: Report an unknown server code

- **WHEN** the CLI receives `client_server_error_unknown`
- **THEN** it exits with status 14 and guides the caller to check the client version before inspecting the outcome

### Requirement: Enroll Workers through the shared client

The client SHALL provide a Worker enrollment operation using a revocable
pairing input with a server origin and Worker scope. It SHALL
treat pairing inputs as secrets and return the server-confirmed
credential to the calling surface for protected storage. The server
SHALL validate expiry, revocation, and scope before enrollment succeeds.

#### Scenario: Enroll a Worker with a Worker pairing input

- **WHEN** a Worker presents an accepted pairing input scoped to Workers
- **THEN** the client returns the scoped credential for protected storage and later configuration resolution

#### Scenario: Reject an invalid pairing input

- **WHEN** the pairing input is malformed, expired, revoked, or outside Worker scope, including a Client-scoped input
- **THEN** enrollment returns a typed non-retryable failure and indicates how to obtain a new pairing input
- **AND** it neither replaces the existing credential nor exposes the pairing input
