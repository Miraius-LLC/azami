# worker-connection Specification

## Purpose

Define how administrators register, replace, and revoke Worker Nodes, how foreground Workers communicate connection changes, and how running Workers handle diagnostic output.

## Requirements

### Requirement: Authorize replacement of an existing Worker enrollment

`azami node add` SHALL require explicit `--replace` when a Worker
credential exists at the same origin, verify the existing Worker and Node
without opening a connection generation, serialize local registration with
an enrollment lock, and preserve the pending attempt across interruption.
Reusing a stored Worker credential SHALL verify it before repairing a
missing saved origin. Failure codes follow
[`cli-failures`](../cli-failures/spec.md).

#### Scenario: Require explicit replacement

- **GIVEN** the account has a saved Worker enrollment at the requested origin
- **WHEN** the requester runs `azami node add` without `--replace`
- **THEN** Azami makes no enrollment change and reports the replacement refusal, or verifies the stored credential with the Server before repairing a missing saved origin

#### Scenario: Wait for a concurrent local operation

- **WHEN** another local registration holds the enrollment lock
- **THEN** the command stops before making enrollment changes and reports the retry-safe lock failure

#### Scenario: Continue after explicit approval

- **GIVEN** a verified Worker enrollment and an explicitly requested `--replace` at the same origin
- **WHEN** the code request is approved
- **THEN** the new credential is verified for the same Node before local promotion
- **AND** an incomplete attempt keeps its recovery record and does not switch to a different origin

#### Scenario: Register for the first time

- **WHEN** the requester has no existing enrollment at the accepted origin and completes `azami node add`
- **THEN** Azami confirms the new Node and origin after verifying saved state

### Requirement: Worker transport progress under diagnostic backpressure

Once the Worker enters its operational loop, diagnostic output SHALL NOT
block Delivery, heartbeats, reconnect, or graceful shutdown. A diagnostic
sink failure SHALL NOT change the protocol outcome or exit status. This
protection SHALL apply automatically in manual and managed operation.

#### Scenario: Sink stops accepting output during delivery

- **WHEN** the diagnostic sink blocks while the Worker handles an offer
- **THEN** delivery handling and its protocol outcome continue subject to their existing deadlines
- **AND** heartbeats and Receipt handling continue while the connection remains available

#### Scenario: Sink stays blocked across an outage

- **WHEN** a connection drops and the diagnostic sink remains blocked through recovery
- **THEN** the Worker continues its existing reconnect schedule and resumes receiving offers and sending heartbeats on the new connection

#### Scenario: Sink returns a write error

- **WHEN** the diagnostic sink closes or fails during operation
- **THEN** diagnostic loss does not panic the Worker, cause reconnect, or change its exit status

### Requirement: Worker diagnostic ordering and loss

With a healthy sink and available capacity, the Worker SHALL preserve the
existing diagnostic records, destination, sampling, and emission order.
Buffering SHALL be bounded. Records discarded by the Worker before writing
SHALL be discarded whole. Retained records SHALL preserve relative order.

#### Scenario: Diagnostic capacity is exhausted

- **WHEN** incoming diagnostics exceed the bounded queue capacity
- **THEN** routine records yield to connection transitions and actionable failures
- **AND** the first queued causal record stays protected until taken by the writer
- **AND** a newer priority record can evict older unprotected priority records after routine records are exhausted
- **AND** omission counts for routine and priority records are reported best effort when output progresses again

#### Scenario: Normal output and foreground notices

- **WHEN** the sink drains normally and queue capacity remains available
- **THEN** the original diagnostic content and order are preserved with no omission notice
- **AND** the existing localized foreground notices, JSON behavior, and stdout output rules continue to apply

### Requirement: Bounded Worker output at exit

From transport cleanup completion, the stopping notice, diagnostic drain,
final stdout or stderr result, and managed log drain SHALL share one 500
millisecond deadline. Output SHALL NOT delay exit past that budget. Final
reports SHALL have reserved bounded capacity. The operational exit code
SHALL survive output loss. Pre-operational startup output remains outside
this guarantee.

#### Scenario: Termination while a write stays blocked

- **WHEN** a Worker receives a supported shutdown signal while a diagnostic write is blocked
- **THEN** it performs its existing Delivery and Receipt cleanup
- **AND** it exits without waiting for the sink or writer after the shared deadline expires

#### Scenario: Successful JSON result shares a blocked pipe with stderr

- **WHEN** a Worker completes successfully in JSON mode with stdout and stderr on the same full pipe
- **THEN** it offers the normal JSON result for bounded output and exits successfully by the shared deadline even if the result cannot be written

#### Scenario: Failure after the operational loop starts

- **WHEN** the Worker exits on an operational failure with an overloaded or blocked sink
- **THEN** it offers the failure report using reserved capacity and returns its established failure code even if the report cannot be written

### Requirement: Present foreground Worker connection transitions

The running Worker SHALL show concise lifecycle notices on stderr only when
stdout and stderr are terminals and JSON mode is off. Notices SHALL use the
resolved CLI presentation language. They SHALL describe connection state and
keeping the terminal open without claiming Delivery success or Run completion.

#### Scenario: First successful connection

- **WHEN** the first authenticated connection and Delivery subscription open and required local receipt-node selection and observation initialization/restart (including required catalog construction) succeed
- **THEN** the terminal announces that the Worker is connected and running
- **AND** it adds keep-open and Ctrl+C guidance only if this is the first connection-state notice in this process
- **AND** it does not announce success before both subscription opening and local initialization succeed

#### Scenario: Established connection is lost and retryable

- **WHEN** an established connection is lost and automatic reconnect will continue
- **THEN** the terminal says the connection was interrupted and it is waiting for a stable connection, once until stable recovery
- **AND** it does not repeat keep-open or Ctrl+C guidance
- **AND** successive retries and heartbeats do not repeat human notices

#### Scenario: Connection is restored

- **WHEN** a replacement authenticated connection and Delivery subscription open, required local receipt-node selection and observation initialization/restart (including required catalog construction) succeed, and that connection then remains up for two continuous seconds
- **THEN** the terminal announces that the connection is restored and the Worker is running
- **AND** it does not repeat keep-open or Ctrl+C guidance or announce success before local initialization succeeds

#### Scenario: Server is unavailable before any successful connection

- **WHEN** the first connection attempt fails and automatic retry will continue
- **THEN** the terminal says it is not connected yet and is retrying automatically, once until connection succeeds or the Worker stops
- **AND** this first notice includes the one-time keep-open and Ctrl+C guidance
- **AND** the first later success uses the short first-connection notice without repeating that guidance

#### Scenario: Graceful interruption

- **WHEN** Ctrl+C or a supported termination signal requests shutdown while connected or waiting to retry
- **THEN** the terminal announces that the Worker is stopping
- **AND** it cancels pending recovery notices and emits no later connection or stopped-completion notice
- **AND** existing completion behavior, failure diagnostics, and exit status remain unchanged

#### Scenario: Nonretryable failure

- **WHEN** startup or connection ends with a nonretryable failure
- **THEN** the existing failure diagnostic and exit status remain authoritative
- **AND** the terminal does not promise automatic retry or print a successful stopped notice

### Requirement: Coalesce rapid Worker connection changes

After a connection interruption, human output SHALL remain in a waiting-for-stability
state until the latest initialized connection stays up for two continuous seconds.
Repeated losses SHALL cancel pending recovery notices without repeating the waiting
line. This presentation interval SHALL NOT delay transport work or diagnostics.
Keep-open and Ctrl+C guidance SHALL appear only once per process.

#### Scenario: Three rapid loss and recovery cycles

- **WHEN** three losses and initialized recoveries occur with less than two seconds between each recovery and the next loss
- **THEN** only one interruption/waiting line is added during that episode
- **AND** if the final connection remains up, one short recovery line appears after two stable seconds without requiring another connection event
- **AND** every existing lost/recovered diagnostic and sampled attempt record is still emitted unchanged

#### Scenario: Final state remains disconnected

- **WHEN** another loss occurs before the pending recovery interval expires and the Worker remains disconnected
- **THEN** pending recovery is cancelled and the last human connection notice remains waiting for stability
- **AND** no stale connected or recovered notice is emitted

#### Scenario: Loss or shutdown races with recovery display

- **WHEN** a recovery timer becomes due after a newer loss, terminal failure, or shutdown has already been observed
- **THEN** the latest state takes precedence and no notice for the earlier connection generation is emitted
- **AND** shutdown cancels the timer and a terminal failure retains its existing diagnostic as the outcome

#### Scenario: Local initialization fails after subscription opening

- **WHEN** required local initialization fails after either the first or a replacement Delivery subscription opens
- **THEN** no connected or recovered human notice is scheduled or emitted for that connection
- **AND** the existing failure handling remains unchanged

### Requirement: Preserve Worker automation and diagnostic output

Foreground notices SHALL leave existing diagnostic records, their destinations,
fields, language, and sampling unchanged. They SHALL NOT add output to
nonterminal or JSON invocations, change existing stdout output, or change
transport, retry, shutdown, and failure semantics. Notices SHALL contain no
credentials, pairing input, pasteable secret values, origins, addresses, paths,
or Node identifiers.

#### Scenario: Redirected or unattended Worker

- **WHEN** either stdout or stderr is redirected or the Worker runs without terminal output streams
- **THEN** no foreground notice is emitted
- **AND** existing connection, retry, receipt, and failure diagnostics remain unchanged

#### Scenario: JSON invocation on a terminal

- **WHEN** the Worker runs with JSON mode enabled, even with terminal stdout and stderr
- **THEN** it emits no foreground prose
- **AND** existing operational diagnostics, JSON failure output, and the successful completion result remain unchanged

#### Scenario: Safe localized terminal notices alongside diagnostics

- **WHEN** an English or Japanese foreground Worker loses and restores a connection
- **THEN** human notices use the existing resolved language and contain no connection-specific values
- **AND** existing diagnostic events remain separate records with their existing English codes, timestamps, safe reasons, selected attempt counts, and outage duration

#### Scenario: Enrollment and build identity remain independently owned

- **WHEN** `node add`, `node delete`, or `server node delete` runs, or startup build-identity logging is emitted
- **THEN** this presentation adds no lifecycle notices to enrollment commands and does not modify startup logging

### Requirement: Keep the enrolled Worker and its observations scoped to the current Node

The Server SHALL derive Node identity from the Worker credential for the
registered Server origin. The Worker SHALL protect the credential and
negotiate its current capabilities before opening the outbound stream.
The Server SHALL issue scoped Member credentials only for current verified
Node, seat and conversation bindings.

#### Scenario: An enrolled Worker reconnects

- **WHEN** an enrolled Worker reconnects to its registered Server
- **THEN** its credential SHALL select the same Node and its new generation SHALL publish a fresh snapshot
- **AND** ordered updates SHALL extend the snapshot in that generation

#### Scenario: The observation stream loses continuity

- **WHEN** the Worker lease or observation continuity is lost
- **THEN** the Server SHALL withhold the observations or mark them stale
- **AND** placement SHALL use the Node-scoped projection and opaque binding revisions, independent of pane labels

### Requirement: Negotiate native input capabilities

The common Worker connection SHALL verify the authenticated Node and
its current generation. Before reservation or dispatch, a native route
SHALL require its negotiated input and Receipt capabilities. Receipt
forwarding and observation remain available on qualified connections
without native input permission.

#### Scenario: A required input capability is absent

- **WHEN** the active Worker lacks a capability required for the selected native route
- **THEN** the Server SHALL refuse or defer the route without creating an input permission
- **AND** an authenticated late Receipt can still be correlated with its original attempt

### Requirement: Keep host services scoped to the verified conversation

Workers SHALL use the public integration boundary for observation,
resolved host settings, and any host-assisted input. The adapter SHALL
verify the expected conversation at submission or report the route
unavailable before input. A pane observation alone SHALL NOT prove a
Receipt.

#### Scenario: A window changes conversation before host submission

- **WHEN** the expected conversation is no longer current
- **THEN** the host service SHALL refuse input without reporting a handoff

### Requirement: Identify the requester before approving Node registration

The requesting CLI SHALL send the local machine name when it is available
and fits the existing enrollment label constraints. The approval preview
SHALL identify the name as self-reported and unverified and remind the
administrator to approve only a registration they started on the intended
machine.

#### Scenario: Review a named machine

- **WHEN** an administrator previews an enrollment request with a machine name
- **THEN** the preview shows the name as self-reported and unverified alongside the Server origin, expiry, and requested effects
- **AND** the preview asks the administrator to approve only a registration they started on the intended machine

#### Scenario: Review a request without a machine name

- **WHEN** the requesting CLI cannot supply a machine name
- **THEN** the preview indicates the name is unavailable and the registration can proceed with the existing approval checks

### Requirement: Approve a reviewed registration with its code

The requester SHALL show one approval code. After the preview, `y` or `Y` SHALL
approve the request and any other input SHALL leave it unapproved. The code
SHALL keep its expiry, single use, and failed-attempt limits.

#### Scenario: Approve a reviewed request

- **WHEN** the administrator enters the code, reviews the preview, and types `y` or `Y`
- **THEN** the Server approves that request in one step

#### Scenario: Decline a reviewed request

- **WHEN** the administrator enters anything other than `y` or `Y` after the preview
- **THEN** the request stays unapproved

### Requirement: Acknowledge enrolled Worker administration

Successful `azami node add` SHALL acknowledge the Node ID and validated
server origin after confirming saved state. Successful `azami server node delete`
SHALL acknowledge the requested Node ID and origin after the Server confirms
revocation. Human acknowledgments SHALL be localized. When JSON success
output is supported, its single result SHALL carry `node_id`,
`server_url`, and `status` without a credential value.

#### Scenario: Revoke an enrolled Worker

- **WHEN** a server-local administrator revokes a specific Worker Node with `azami server node delete`
- **THEN** the CLI reports the confirmed revocation without reading or showing a bearer

### Requirement: Preserve Member exchange failure classification after pairing retirement

Member exchange SHALL authenticate the enrolled Worker and require the
requested Member capability. On authentication rejection, it SHALL use
anonymous code-enrollment capability discovery at the verified origin
to distinguish a supporting peer's rejection from an incompatible peer.
This discovery SHALL grant no authority or Worker generation.

#### Scenario: Distinguish valid, rejected, and incompatible exchange

- **GIVEN** a current peer supports the required exchange
- **WHEN** a valid enrolled Worker requests it
- **THEN** exchange succeeds without legacy pairing discovery
- **AND** a revoked or otherwise rejected Worker on that peer receives remote authentication rejection
- **AND** a peer missing the required discovery or exchange capability is reported as incompatible
- **AND** a trust, transport, or deadline failure keeps its own classification
