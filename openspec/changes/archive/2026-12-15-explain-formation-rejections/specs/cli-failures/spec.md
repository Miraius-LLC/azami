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
