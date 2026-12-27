## ADDED Requirements

### Requirement: Source seat verification precedes Team name selection

Message preparation SHALL distinguish an absent sender seat from a source
Team name that does not match any verified seat.

#### Scenario: The sender specifies a Team while their seat is missing

- **WHEN** the source binding identifies no current seat and the sender supplied a Team name
- **THEN** preparation reports the missing source seat before resolving the Team name
- **AND** no Message is submitted
