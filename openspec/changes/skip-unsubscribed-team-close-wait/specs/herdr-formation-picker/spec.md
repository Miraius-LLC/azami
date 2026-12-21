## ADDED Requirements

### Requirement: Skip the closure notice wait without recipient subscriptions

After recording advance notices and before attempting handoff, the Server
SHALL check whether at least one of the captured recipient Nodes has a live
Worker delivery subscription. If none do, it SHALL proceed to the existing
final Close checks immediately and report all recorded notice Roles as
unconfirmed. If at least one does, it SHALL use the existing bounded handoff
and correction procedure.

#### Scenario: No notice recipient has an active subscription

- **WHEN** advance notices have been recorded and every recipient lacks a live delivery subscription
- **THEN** the Server attempts the final Close without waiting for notice handoff
- **AND** the successful result reports the notice Roles as unconfirmed

#### Scenario: A notice recipient is subscribed

- **WHEN** at least one captured recipient has a live delivery subscription after the notices are recorded
- **THEN** the Server gives the existing handoff procedure up to five seconds before the final Close checks
