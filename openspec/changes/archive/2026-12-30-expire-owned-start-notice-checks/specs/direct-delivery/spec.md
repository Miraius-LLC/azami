## ADDED Requirements

### Requirement: Stop reconciling expired owned start-unconfirmed notices

The Worker SHALL stop read-only delivery checks for an owned start-unconfirmed notice at its stored retention deadline.

#### Scenario: The outcome of an owned notice submission is uncertain

- **WHEN** an owned conversation may have accepted a start-unconfirmed notice and the result is uncertain
- **THEN** the Worker SHALL check delivery without entering the notice again
- **AND** the Worker SHALL finish the local attempt when the notice deadline passes
