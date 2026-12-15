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
