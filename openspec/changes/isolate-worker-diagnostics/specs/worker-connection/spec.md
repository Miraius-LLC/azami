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
- **AND** a newer priority record can replace the oldest waiting priority record if only priority records remain
- **AND** a count of omitted records is reported best effort when output progresses again

#### Scenario: Normal output and foreground notices

- **WHEN** the sink drains normally and queue capacity remains available
- **THEN** the original diagnostic content and order are preserved with no omission notice
- **AND** the existing localized foreground notices, JSON behavior, and stdout output rules continue to apply

### Requirement: Bounded diagnostic drain at Worker exit

After operational cleanup, the Worker SHALL allow at most 500 milliseconds
of additional waiting for diagnostic output across all its writers.
Undelivered diagnostics SHALL NOT delay exit past that budget.
Delivery outcomes and Receipt persistence SHALL remain independent of
diagnostic loss.

#### Scenario: Termination while a write stays blocked

- **WHEN** a Worker receives a supported shutdown signal while a diagnostic write is blocked
- **THEN** it performs its existing transport and Receipt cleanup
- **AND** it exits without waiting for the sink or writer after the shared diagnostic budget expires

#### Scenario: Failure after the operational loop starts

- **WHEN** the Worker exits on an operational failure
- **THEN** it offers the existing terminal failure report to the same bounded diagnostic path
- **AND** it returns the established exit code even if the report cannot be written
