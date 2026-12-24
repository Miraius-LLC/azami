## ADDED Requirements

### Requirement: Require owned Codex authority for roles in the activated retirement scope

Azami SHALL preserve eligible stock Codex authority through Stages A and
B. Once both stages and the approved coordinator workflow qualify,
Azami SHALL apply stock rejection only to the approved roles. For those
roles, legacy and current entry points SHALL require positive owned
evidence for the current Worker generation, pane, launch, provider,
revision and placement.

#### Scenario: Use a stock seat during qualification

- **WHEN** Stage A or B is in qualification
- **THEN** existing eligible stock Codex discovery, seating, recovery, credential issuance and use, Prepare, Execute, and direct operations remain available

#### Scenario: Retain the authorized stock coordinator role

- **GIVEN** the approved scope retains stock coordinators
- **WHEN** a caller proves the authorized current coordinator role or a qualified vacant coordinator entry at the applicable boundary
- **THEN** the approved coordinator path remains available and grants no ordinary Member access

#### Scenario: An older Worker is still active

- **WHEN** activation finds an older Worker generation able to publish terminal observations or exercise Delivery authority without negotiating ownership
- **THEN** activation stays blocked until that generation and its authority are retired
- **AND** its later reconnection cannot reestablish that authority

#### Scenario: A stock Codex seat still exists at activation

- **WHEN** an old CLI, an issued legacy credential, a saved placement, or a late observation or hook presents an independently launched Codex session for a retired role
- **THEN** the Server refuses explicit seating or recovery to that target, credential issuance and use, Prepare, Execute and direct Member operations
- **AND** the user can continue ordinary work in the provider TUI

### Requirement: Order attachment withdrawal and final authorization

The seat identity SHALL include a nonreusable launch ID. Loss or replacement
of the verified Worker connection SHALL invalidate that attachment and its
preparations immediately. The Server SHALL order withdrawal, protected
response release and Result
commit at the same per-Node gate. The final write guard SHALL cover
completion or a determined unknown outcome. Pending withdrawal SHALL
bar subsequent admission for that attachment.

#### Scenario: The Worker is replaced while the owner stays alive

- **WHEN** the replacement Worker proves continuity of the same live owner, provider, tool adapter, window and stdio conversation
- **THEN** it SHALL register the same launch and placement under a fresh Worker generation
- **AND** Member operations SHALL require fresh preparation and current observation before resuming
- **AND** the foreground client SHALL keep the provider process, thread, terminal input and ongoing turn across the interruption

#### Scenario: The same Worker reconnects while the owner stays alive

- **WHEN** a POSIX Worker loses its Server connection and the same process reconnects
- **THEN** it SHALL reuse the existing attachment verification for the same live owner, provider, tool adapter, window and stdio conversation
- **AND** ending the local relay while awaiting an input outcome SHALL preserve the verified launch's ability to reattach
- **AND** the live launch SHALL remain eligible to reattach regardless of the duration of the Server outage
- **AND** it SHALL register the same launch in the new generation without reusing the old generation's authority or issuing input for an uncertain prior admission
- **AND** it SHALL resume eligible waiting Deliveries without a Worker or provider restart

#### Scenario: The owner exits and a new launch starts

- **WHEN** a verified new owned Codex launch replaces a confirmed ended launch of the same provider in the same unique, recorded window on the same Node and pane
- **THEN** the existing observation rebind SHALL create a fresh placement for the same Member in an open Team with a vacant destination
- **AND** the old placement, credentials and preparations SHALL stay invalid

#### Scenario: Continuity cannot be proved

- **WHEN** a different window opens, the old launch is still alive or its end is unconfirmed, or a repeated native ID or late notification is the only continuity evidence
- **THEN** Azami SHALL leave the placement unchanged and SHALL grant no Member authority through that evidence
- **AND** any move outside verified same-window continuation SHALL require existing authorized seating

#### Scenario: A prepared Member loses the connection

- **GIVEN** a read or Result was prepared for a launch
- **WHEN** the launch is lost before the client releases a read response or sends Execute
- **THEN** buffered Task content is withheld and no new Result Execute is dispatched by that launch
- **AND** the local check applies after Prepare, before dispatch and before delivering buffered tool responses

#### Scenario: Withdrawal wins before write commit

- **GIVEN** a Result Execute reached the Server and its write transaction has checked the current attachment, placement and authorization
- **WHEN** the Server orders withdrawal before the final commit decision
- **THEN** the transaction rolls back and the Ledger contains no Report body, Event or command result from that attempt

#### Scenario: The write wins before withdrawal

- **WHEN** a Result reaches final authorization and starts COMMIT first
- **THEN** the Server preserves at most one effect under the original Command ID or reports an unknown outcome if it cannot confirm completion
- **AND** no later admission under the withdrawn attachment succeeds
