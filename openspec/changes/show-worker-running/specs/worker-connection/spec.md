## ADDED Requirements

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

- **WHEN** pairing, join, recover, or revoke runs, or startup build-identity logging is emitted
- **THEN** this presentation adds no lifecycle notices to enrollment commands and does not modify startup logging
