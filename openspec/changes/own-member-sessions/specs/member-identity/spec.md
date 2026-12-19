## ADDED Requirements

### Requirement: Authorize Codex Members only through an owned launch

Azami SHALL authorize Codex Members only with positive owned-launch
evidence from an enrolled Worker that negotiated ownership. The Server
SHALL verify the current Worker generation, pane, launch identity,
provider kind, revision and placement. This applies to legacy as well
as current Member entry points.

#### Scenario: An older Worker is still active

- **WHEN** activation finds an older Worker generation able to publish terminal observations or exercise Delivery authority without negotiating ownership
- **THEN** activation stays blocked until that generation and its authority are retired
- **AND** its later reconnection cannot reestablish that authority

#### Scenario: A stock Codex seat still exists at activation

- **WHEN** an old CLI, an issued legacy credential, a saved placement, or a late observation or hook presents an independently launched Codex session
- **THEN** the Server refuses explicit seating or recovery to that target, credential issuance and use, Prepare, Execute and direct Member operations
- **AND** the user can continue ordinary work in the provider TUI

### Requirement: Order attachment withdrawal and final authorization

The seat identity SHALL include a nonreusable launch generation. Exit,
replacement or loss of the verified connection SHALL invalidate it. The
Server SHALL order withdrawal, protected response release and Result
commit at the same per-Node gate. The final write guard SHALL cover
completion or a determined unknown outcome. Pending withdrawal SHALL
bar subsequent admission for that attachment.

#### Scenario: The same native ID appears again

- **WHEN** a replacement launch returns the same provider conversation ID or an old notification arrives late
- **THEN** the old seat remains invalid and a fresh explicit placement is required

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
