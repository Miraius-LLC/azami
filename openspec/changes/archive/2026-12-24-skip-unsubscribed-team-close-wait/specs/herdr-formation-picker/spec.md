## ADDED Requirements

### Requirement: Skip the closure notice wait without live direct-capable recipient connections

After recording advance notices, the Server SHALL check the current Worker
generation for each captured recipient Node. If none is live and advertises
direct delivery, it SHALL check recorded receipts once and proceed to Close
without waiting, reporting only Roles without confirmation. Otherwise it
SHALL use the existing bounded handoff before the final Close checks.

#### Scenario: No notice recipient has a live connection

- **WHEN** advance notices have been recorded and every recipient lacks a live Worker connection
- **THEN** the Server attempts the final Close without waiting for notice handoff
- **AND** the successful result reports only the Roles without recorded confirmation

#### Scenario: The only recipient has a generation-only connection

- **WHEN** the only captured recipient Worker has handshaken without direct delivery support and has no observations or subscription
- **THEN** the Server checks the recorded receipt state and attempts the final Close without waiting for handoff

#### Scenario: A notice recipient is reconnecting

- **WHEN** a captured recipient has completed Handshake advertising direct delivery for the current generation and has yet to subscribe
- **THEN** the Server keeps the existing bounded notice wait
- **AND** a subscription and receipt within that window can confirm the notice before Close

#### Scenario: A notice recipient is subscribed

- **WHEN** at least one captured recipient has a live direct delivery subscription after the notices are recorded
- **THEN** the Server gives the existing handoff procedure up to five seconds before the final Close checks
