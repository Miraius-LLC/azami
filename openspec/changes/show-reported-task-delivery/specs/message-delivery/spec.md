## ADDED Requirements

### Requirement: Record verified Claude socket handoff separately from turn start

The Worker SHALL record a Worker-sourced `received` Receipt when it writes
the complete Delivery frame to the verified Claude Code socket. Turn start
SHALL still require separate agent-side evidence.

#### Scenario: A complete write reaches a verified socket

- **WHEN** a Worker writes the complete frame to the verified destination socket
- **THEN** it records `received` once for the admitted Delivery even without a turn-start Receipt

#### Scenario: The Server connection drops before the Receipt is confirmed

- **WHEN** a Worker has written the complete frame and loses its Server connection before recording the Receipt is confirmed
- **THEN** it retains the Receipt for that Delivery in memory and retries it with the same Command ID on reconnection as the same Node
- **AND** this retry does not write any input to the socket

#### Scenario: A write can have sent only part of a frame

- **WHEN** a socket write can have sent bytes but the Worker cannot confirm the complete frame was written
- **THEN** it leaves input unconfirmed and does not resend automatically

#### Scenario: Codex acknowledges queue insertion

- **WHEN** Codex acknowledges queue insertion without evidence of input acceptance
- **THEN** the Worker does not use the acknowledgement as a Receipt
