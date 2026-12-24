## ADDED Requirements

### Requirement: Scoped recovery and Report acknowledgment

The CLI SHALL report recorded effects separately from notification delivery and provide recovery using the acting Team when verified.

#### Scenario: A short Message reference is unavailable

- **WHEN** a Message read rejects a short reference after establishing the acting Team
- **THEN** the next command opens received Message history for that Team

#### Scenario: A Coordinator supplies an unavailable Task recipient

- **WHEN** a Coordinator's Task recipient cannot be resolved in the selected Team
- **THEN** the CLI reports `message_destination_unavailable`, available scoped recipients when known, and the Team's Member list as the next command

#### Scenario: A Result is acknowledged

- **WHEN** a Result is recorded or reconciled
- **THEN** the CLI confirms its recording and shows the notification state established by the response
- **AND** obtaining that state does not require another read
