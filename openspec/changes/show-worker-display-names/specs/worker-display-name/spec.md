# Worker Display Name

## Purpose

Allow coordinators to identify the machine behind an authorized Member seat
before assigning a Task, using a display name associated with its Node.

## ADDED Requirements

### Requirement: An enrolled Worker can publish one optional display name

A Worker SHALL be able to publish a display name on its existing connection
handshake using its enrolled credential. The Server SHALL store it on the
registration authenticated by that handshake. An omitted name SHALL preserve
the existing value, and an explicitly empty name SHALL clear it. The Server
SHALL ignore an invalid name and retain any previous value.

#### Scenario: A Worker already has seats

- **WHEN** a Worker with existing seats starts with `display_name = "build-box"`
  and connects with its existing credential
- **THEN** the registration stores the name and keeps the same Node ID,
  credentials, and seats without requiring an Operator token

#### Scenario: A Worker rolls back to an older build

- **WHEN** a previously named Worker reconnects with a handshake that omits the name
- **THEN** the Worker connects and the name remains on the registration

#### Scenario: A Worker clears a stored name

- **WHEN** the same Worker sends an explicitly empty name
- **THEN** an authorized seat read shows its Node ID without a display name

#### Scenario: A rejected handshake carries a name

- **WHEN** a Worker presents a revoked or rejected credential with a name
- **THEN** no registration is updated

### Requirement: Authorized seat detail displays the name beside the Node ID

The CLI SHALL show a stored name alongside the existing Node ID in seat
detail visible through `team show` and `member show`. JSON SHALL preserve
`seat.node_id` and add optional `seat.node_display_name`. Authorization and
`--machine` SHALL continue to use the existing identity rules and IDs.
The Server SHALL allow two registrations to store the same display name.

#### Scenario: Two Members sit on Nodes with the same display name

- **WHEN** the coordinator views the Team and both registrations are named `build-box`
- **THEN** each Member's seat shows the name and its own Node ID

#### Scenario: The named Worker is offline

- **WHEN** an authorized reader views a seat on a named, non-revoked Node
  whose Worker is disconnected
- **THEN** the reader still sees the stored name and Node ID

#### Scenario: A Member cannot inspect another Member's seat

- **WHEN** an ordinary Member requests a seat outside their existing visibility
- **THEN** the response gives that Member no additional seat or name information

#### Scenario: An older Server or an unnamed registration supplies ID-only detail

- **WHEN** a seat has a Node ID and no display name in the response
- **THEN** the CLI displays the Node ID and JSON omits `seat.node_display_name`
