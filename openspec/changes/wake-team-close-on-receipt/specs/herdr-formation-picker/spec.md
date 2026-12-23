## ADDED Requirements

### Requirement: Wake Team closure on a recorded notice receipt

A Server waiting for Team closure notices SHALL use receipt notifications to check committed handoff state within the existing five-second deadline.

#### Scenario: A receipt arrives while Close is waiting

- **WHEN** a captured recipient's notice receipt commits during the wait
- **THEN** Close checks its committed status after the signal
- **AND** a confirmed recipient is omitted from the unconfirmed Roles

#### Scenario: No receipt arrives before the deadline

- **WHEN** an eligible recipient disconnects or does not confirm its notice
- **THEN** Close retains the existing deadline and reports the recipient as unconfirmed if its receipt remains absent
