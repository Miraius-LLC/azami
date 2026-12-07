## ADDED Requirements

### Requirement: Use one shared central server client

The CLI, Worker, MCP, and Herdr host operations SHALL use the shared
`azami-client` transport. The library SHALL use the checked-in Connect
bindings from `azami-protocol`. Herdr SHALL access server operations
through its public plugin host contract.

#### Scenario: Invoke an operation through the Herdr host

- **WHEN** Herdr requests a central server operation
- **THEN** the host calls the shared client through the public plugin contract
- **AND** the plugin has no direct dependency on the client, Formation, or storage

### Requirement: Connect with protected configuration

The client SHALL take the API origin and a scoped bearer credential from
`azami-config`. It SHALL verify TLS trust and hostname for HTTPS, allow
HTTP only to a loopback IP address, and reject URL credentials and
redirects. The client SHALL hold credentials in a redacting type and omit
secrets and credential-bearing inputs from logs and errors.

#### Scenario: Reject an insecure remote connection

- **WHEN** the configured remote origin uses HTTP or fails TLS validation
- **THEN** the client returns a typed connection failure without sending the token

#### Scenario: Authenticate with a resolved token

- **WHEN** a call uses valid resolved client or Worker settings
- **THEN** the client sends the scoped token as bearer authorization
- **AND** the token is absent from logs and failure output

### Requirement: Negotiate a compatible protocol

The client SHALL perform a handshake before other operational RPCs on
each new connection. The initial client SHALL advertise the inclusive
wire range `[1, 1]) and verify that the selected version is the highest
version in the overlap. The client SHALL call optional operations only
when advertised and SHALL ignore unknown capabilities.

#### Scenario: Reconnect after server replacement

- **WHEN** a client reconnects to a server supporting wire version 1
- **THEN** it negotiates version 1 before sending another operational call

#### Scenario: Reject incompatible or invalid version information

- **WHEN** the peer offers no common version or sends invalid negotiation data
- **THEN** the client returns a typed compatibility failure with an update or configuration action
- **AND** it does not attempt an operational call

### Requirement: Bound calls and preserve command identity on retry

The client SHALL bound each unary call by one finite deadline spanning
connection setup and retries. It SHALL retry a transient failure at most
once automatically when sufficient time remains. A mutation SHALL be
retried only when idempotency for that operation is guaranteed by the
negotiated server contract. The retry SHALL use the original command ID,
intent, and authenticated actor against the same deployment.

#### Scenario: Recover an eligible mutation after a lost response

- **WHEN** an idempotent mutation commits and its response is lost
- **THEN** the retry sends the original command unchanged
- **AND** the server returns its recorded result without applying the command again

#### Scenario: Stop after a deadline without a retry guarantee

- **WHEN** a mutation may have reached the server before its deadline
  and the server does not guarantee idempotency
- **THEN** the client reports `client_deadline_exceeded` with an uncertain outcome
- **AND** retry safety is false and the next action is to inspect the outcome

#### Scenario: Exhaust the deadline for a retry-safe call

- **WHEN** the deadline expires before an otherwise safe retry can complete
- **THEN** the client returns a typed deadline failure
- **AND** its retry guidance preserves the original command ID for a mutation

### Requirement: Keep failure codes stable and presentation local

The client SHALL return typed failure codes, retry safety, and semantic
next actions. It SHALL preserve supported server codes and handle unknown
codes without assuming they are safe to retry. The server SHALL keep
failure classifications language-neutral. Callers SHALL localize readable
output and use the shared failure convention for command guidance and,
where applicable, process status.

#### Scenario: Report a command identity conflict

- **WHEN** the server rejects a different intent submitted with an existing command ID
- **THEN** the client preserves `ledger_command_conflict` with retry safety false
- **AND** the CLI renders the shared failure report with a corrective command
  and the status assigned by the CLI failure contract

#### Scenario: Receive an unrecognized failure code

- **WHEN** a newer server returns a failure code unknown to the client
- **THEN** the client returns a typed unknown-code failure with retry safety false
- **AND** the caller renders a safe fallback without raw server text

### Requirement: Enroll Clients and Workers through the shared client

The client SHALL provide an enrollment operation for Clients and Workers
using a revocable pairing input with a server origin and scope. It SHALL
treat pairing inputs as secrets and return the server-confirmed
credential to the calling surface for protected storage. The server SHALL validate expiry, revocation,
and scope before enrollment succeeds.

#### Scenario: Enroll a Worker with a Worker pairing input

- **WHEN** a Worker presents an accepted pairing input scoped to Workers
- **THEN** the client returns the scoped credential for protected storage and later configuration resolution

#### Scenario: Reject an invalid pairing input

- **WHEN** the pairing input is malformed, expired, revoked, or scoped for another role
- **THEN** enrollment returns a typed non-retryable failure and indicates how to obtain a new pairing input
- **AND** it neither replaces the existing credential nor exposes the pairing input
