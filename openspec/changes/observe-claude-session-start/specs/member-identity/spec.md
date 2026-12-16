## ADDED Requirements

### Requirement: Observe the current foreground Claude session

Azami SHALL reconcile the current foreground Claude session using the
local process and registration evidence. An authenticated local
SessionStart MAY prompt this reconciliation. The reconciliation SHALL
also cover Claude windows with a missing provider ID and a lost
notification. The Worker and CLI SHALL use the same checks and prefer
the verified foreground identity over conflicting provider metadata.

#### Scenario: A foreground fork leaves the pane provider behind

- **WHEN** the provider reports A or has no session ID and the foreground Claude process and its current native registration verify B
- **THEN** the Worker publishes B for the picker and the CLI resolves B at that target
- **AND** an operation pinned to A cannot continue against B

#### Scenario: The native socket is temporarily unavailable for a matching seat

- **WHEN** the current foreground and registration still identify A at its existing seat and the native socket temporarily becomes unavailable
- **THEN** ordinary reads and writes can still use the matching placement under the existing authorization checks
- **AND** the observation cannot authorize new placement or native input from that evidence alone

#### Scenario: An authenticated foreground report disagrees with the registration

- **WHEN** the verified foreground process reports B while the current registration still identifies A
- **THEN** Azami waits for fresh agreeing evidence before publishing B
- **AND** stale provider metadata for A cannot restore the earlier observed binding

#### Scenario: A background or stale hook reports another session

- **WHEN** a SessionStart report cannot be associated with the current foreground process and native registration
- **THEN** the report cannot set the observed identity
- **AND** incomplete evidence cannot establish a replacement session or loss of the old placement

### Requirement: Keep session observation separate from seat authorization

A SessionStart notification SHALL NOT create or move a seat, grant
Member credentials, or redirect a Delivery. A changed session SHALL
use explicit placement recovery. A notice retains its original
deadline. Input of unknown outcome SHALL NOT be sent again on the
strength of the session observation.

#### Scenario: The same foreground process changes its session ID

- **WHEN** the same verified foreground Claude process changes from A to B
- **THEN** Azami can observe B without user action while the authorized placement remains on A
- **AND** native input still verifies the original Delivery target and session immediately before submission

#### Scenario: The authorized actor restores placement

- **WHEN** the current coordinator restores a Member seat or the owning Operator restores the displaced coordinator seat through the respective recovery flow
- **THEN** any eligible Delivery follows the existing recovery and Receipt rules from that confirmed placement
- **AND** expired notices and Deliveries with unknown input outcomes are not resent
