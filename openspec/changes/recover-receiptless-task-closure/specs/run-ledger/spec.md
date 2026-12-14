## ADDED Requirements

### Requirement: Recover Task closure when a Result has no Receipt

The Operator SHALL be able to abandon unresolved Delivery input with the
existing reasoned abandonment after the input lease and grace period expire.
The coordinator SHALL then be able to close the same Task if it meets all
remaining closure conditions. The Result SHALL remain available. Abandonment
SHALL NOT create a Receipt or authorize another input attempt.

#### Scenario: A Result arrives without a hook Receipt

- **WHEN** a Task has a Result and its Delivery has unresolved admitted input
- **THEN** closing the Task before abandonment is refused, even after lease expiry
- **AND** the Operator can record abandonment after the lease and grace period
- **AND** the coordinator can close the same Task and read its original Result

### Requirement: Distinguish hook Receipt intake failures

Worker diagnostics SHALL distinguish failures reading a local hook report,
verifying its session, retaining it, and acknowledging saved evidence.
Session and persistence failures SHALL include the parsed Delivery ID when
available. I/O diagnostics SHALL include the available error kind.
Diagnostics SHALL exclude prompt text, session identity, and correlation
credentials.

#### Scenario: A full foreground queue pauses intake

- **WHEN** the foreground Worker pauses intake while its queue is full
- **THEN** it emits one waiting event for that pause
- **AND** a wakeup while the queue is still full produces no additional intake event

#### Scenario: A saved Receipt cannot be acknowledged to the hook

- **WHEN** the Worker stores a validated Receipt and writing its acknowledgement fails
- **THEN** diagnostics identify the acknowledgement stage
- **AND** the saved Receipt remains eligible for forwarding
