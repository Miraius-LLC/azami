# Worker Display Name

## Purpose

Allow coordinators to identify the machine behind an authorized Member seat
before assigning a Task, using a display name associated with its Node.

## ADDED Requirements

### Requirement: An enrolled Worker can publish one optional display name

A Worker SHALL be able to publish a name using its enrolled credential. The
Server SHALL attempt to store it on the authenticated registration within
the remaining connection budget, after releasing the admission and
observation locks and Ready reference. Omission SHALL preserve the stored
name. Only an exact empty string SHALL request clearing it. A nonempty
name SHALL be accepted if it is a single line of at most 128 UTF-8 bytes.
The Server SHALL ignore invalid names.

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

#### Scenario: Two accepted connections use the same credential

- **WHEN** a newer connection persists a name or clears it while an older
  connection's name write is delayed
- **THEN** the older connection cannot overwrite the newer value

#### Scenario: The name write stalls or fails

- **WHEN** an accepted Worker's optional name write exceeds its available
  time or fails
- **THEN** the admitted Worker can subscribe and receive Delivery
- **AND** another Worker's heartbeat can finish while the name write is pending

### Requirement: Name configuration errors leave the Worker running

The Worker SHALL omit a malformed name and continue startup with one
redacted diagnostic per startup. It SHALL also continue without a name if
the implicit file is absent, unreadable, or malformed, and report implicit
read or parse errors once without file contents. The existing strict
syntax and validation for the other fields of an explicit deployment file
SHALL apply.

#### Scenario: The explicit deployment file has a wrongly typed name

- **WHEN** the Worker starts with an otherwise valid explicit deployment
  file containing `display_name = 42`
- **THEN** it reports the name setting once without its value and connects
  without sending a name

#### Scenario: Another explicit deployment setting is invalid

- **WHEN** the explicit deployment file has invalid syntax or a different
  invalid setting
- **THEN** startup rejects the file under the usual deployment rules

### Requirement: Authorized seat detail displays the name beside the Node ID

Authorized `team show` and `member show` seat detail SHALL show the name
beside the Node ID. JSON SHALL preserve `seat.node_id` and add optional
`seat.node_display_name`. Authorization and `--machine` SHALL retain their
existing rules. The Server SHALL allow duplicate names. If the lookup fails
or cannot finish with time left for the normal response, the Server SHALL
return the authorized seat IDs without names.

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

#### Scenario: The name lookup stalls

- **WHEN** an authorized direct or prepared status read has its seat data
  and the optional lookup stalls
- **THEN** the authorized seat IDs return within the existing status deadline

### Requirement: Explain how to clear a name and who can see it

The configuration guide SHALL explain the saved `HOME`, `XDG_CONFIG_HOME`,
and `--config` selection for installed services. It SHALL explain that
removing the key or file leaves the saved name in place and that setting
`display_name = ""`, restarting the Worker, and running `team show` is the
way to clear the name and verify the result. It SHALL tell users that
authorized seat readers can see the name while the Worker is offline and
to keep secrets and internal machine names out of the setting.

#### Scenario: A person wants to remove a name from an offline seat view

- **WHEN** the person follows the configuration guide
- **THEN** they can locate the service's selected configuration, clear the
  name on the next Worker connection, and verify the Node still appears
  with its ID
