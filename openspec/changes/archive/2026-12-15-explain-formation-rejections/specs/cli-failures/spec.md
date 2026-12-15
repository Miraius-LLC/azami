## ADDED Requirements

### Requirement: Restart Team directory paging after an invalid token

A rejected Team directory cursor SHALL give a first-page command with the original authority and filters and without the rejected token. Invalid filter values SHALL retain the ordinary argument diagnostic.

#### Scenario: Continue using a cursor from a different filter context

- **WHEN** the Team directory rejects the supplied page token
- **THEN** the next command omits the token and preserves the original machine and page-size filters

### Requirement: Explain known ledger write rejections

Formation writes SHALL preserve a recognized invalid Command or invalid Event rejection, and leave unrecognized errors on the generic path. A Report rejected for size SHALL include its byte count and limit, and show how to submit shortened text with the same Command ID. The diagnostic SHALL omit the input and SHALL mark automatic retry unsafe.

#### Scenario: Reject an oversized Report

- **WHEN** the server definitively rejects a Report for size
- **THEN** the CLI shows the size limit and a command preserving the same Command ID, Team, Task and Report kind
- **AND** it instructs the caller to shorten the input before executing that command

### Requirement: Explain unavailable Role creation

When a compatible server handshake omits the required Role addition capability, the CLI SHALL name the missing capability and explain that the server must be updated before sending the seating operation. The diagnostic SHALL preserve the existing public compatibility code, exit status and retry classification.

#### Scenario: An older server cannot add a Role

- **WHEN** Role creation requires `formation.role-addition` and the negotiated peer does not advertise it
- **THEN** the CLI explains the server upgrade and the client sends no picker or seating request

### Requirement: Classify Team read failures

Team reads SHALL distinguish ledger I/O, unreadable history and an unavailable reader after verifying authority. Before verification, a history failure SHALL use the same refusal as an unmatched Team or seat. Safe reads SHALL wait for a transient reader-gate response within the Server replacement retry budget and preserve that reason when the budget expires. Diagnostics SHALL omit raw storage errors.

#### Scenario: A Team read cannot proceed

- **WHEN** a read encounters an unavailable reader or unreadable history
- **THEN** the CLI reports the specific cause and guides the caller to inspect server readiness

#### Scenario: Task write reconciliation cannot verify the author

- **WHEN** Task creation or Report reconciliation cannot establish the caller as the seated author of the recorded command from the ledger
- **THEN** the CLI reports the same unknown outcome whether the record is missing, belongs to another Team, or its history cannot be read

### Requirement: Explain target seating refusals

After coordinator or Operator authority is verified, target seating failures SHALL distinguish a missing usable seat, stale observation and changed selection. Identity pending SHALL retain its existing recovery advice.

#### Scenario: Task assignee has no usable seat

- **WHEN** the verified coordinator assigns a Task and the current assignment target has no usable seat
- **THEN** the CLI identifies the target seating problem and shows a read-only Team inspection command

### Requirement: Explain Worker retirement refusals

A definitive Worker retirement refusal SHALL identify the failing retirement stage or unfinished Delivery evidence. Transient connection loss SHALL remain eligible for existing reconnect behavior. When the old delivery child is retired, the CLI SHALL distinguish a replacement waiting for its generation check from a definitive unsupported retirement capability. The CLI SHALL direct the caller to inspect Worker status when replacement could not proceed safely.

#### Scenario: An unresolved Delivery blocks retirement

- **WHEN** the server declines to seal a paused generation because Delivery evidence is unresolved
- **THEN** the Worker preserves the refusal and reports the last confirmed replacement stage
- **AND** the caller is directed to inspect Worker status
