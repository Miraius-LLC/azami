## ADDED Requirements

### Requirement: Short lookup after a recorded Message write

A recorded Message's terminal response SHALL use its eight-digit lookup reference when available and preserve the sender's Team scope. Uncertain write guidance and JSON SHALL continue to use the original full identifiers.

#### Scenario: A Message is recorded on the sending seat

- **WHEN** the terminal reports a recorded Message with an eight-digit reference
- **THEN** its lookup command uses that reference and supplies no destination or body
