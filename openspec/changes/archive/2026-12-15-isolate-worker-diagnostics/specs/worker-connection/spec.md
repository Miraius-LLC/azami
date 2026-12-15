## ADDED Requirements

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
