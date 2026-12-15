## ADDED Requirements

### Requirement: Recover Task closure when a Result has no Receipt

When the current assignment has a Result from its assignee, the coordinator's
ordinary Task close SHALL record reasoned abandonment of unresolved Delivery
input and close the Task in the same transaction after the input lease and
grace period expire. The Result SHALL remain available. Abandonment SHALL NOT
create a Receipt or authorize another input attempt.

#### Scenario: A Result arrives without a hook Receipt

- **WHEN** a Task has a Result and its Delivery has unresolved admitted input
- **THEN** closing before expiry is refused and the CLI explains that the Result
  was recorded and advises retrying the same close after expiry
- **AND** closing after expiry records abandonment and closure together

#### Scenario: The current assignment has no Result

- **WHEN** no Result exists for the current assignment, including when only a previous assignee reported
- **THEN** close is refused without abandoning input or closing the Task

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
