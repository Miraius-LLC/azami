# worker-display-name Specification

## Purpose

Allow coordinators to identify the machine behind an authorized Member seat
before assigning a Task, using a display name associated with its Node.

## Requirements

### Requirement: An enrolled Worker can publish one optional display name

A Worker SHALL be able to publish a name using its enrolled credential. The
Server SHALL attempt to store it on the authenticated registration after
releasing the admission and observation locks and Ready reference. Omission
SHALL preserve the stored name. Only an exact empty string SHALL request
clearing it. A nonempty name SHALL be accepted if it is a single line of at
most 128 UTF-8 bytes without a NUL character. The Server SHALL ignore
invalid names.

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

#### Scenario: The name write waits and fails

- **WHEN** an accepted Worker's name write is waiting for storage
- **THEN** another Worker's heartbeat can finish during that wait
- **AND** if storage rejects the write, the admitted Worker can still
  subscribe and receive Delivery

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
`seat.node_display_name`. Authorization and `--node` SHALL retain their
existing rules. The Server SHALL allow duplicate names. If the lookup
fails, the Server SHALL return the authorized seat IDs without names.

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

### Requirement: Choose the Worker display name in setup

Full `azami setup` SHALL offer a display name after interactive review and before applying setup. The prompt SHALL explain that authorized readers on the Server can see the name. Agent-scoped setup and the existing terminal consent requirements SHALL be preserved.

#### Scenario: Choose a name with a default

- **WHEN** full interactive setup reaches the name prompt
- **THEN** Enter retains a configured value, including an explicit empty value
- **AND** when the key is absent, the default is the OS machine name with a trailing `.local` removed, if the result is a valid nonempty display name
- **AND** the user may enter a different valid nonempty name

#### Scenario: Run setup with automatic consent

- **WHEN** full setup runs with `-y` or `--yes`
- **THEN** it saves the OS default only when the key is absent and the default is valid

#### Scenario: There is no current name or usable OS name

- **WHEN** the key is absent and setup cannot read a usable OS name
- **THEN** interactive setup offers entry without a default
- **AND** a blank answer, or setup with automatic consent, leaves the key absent

#### Scenario: The name prompt receives end of input

- **WHEN** the name prompt receives end of input before any bytes are read
- **THEN** setup reports that input was closed and stops before saving a name or applying the plan

### Requirement: Save the chosen name for the selected Worker

Setup SHALL edit only `[worker].display_name` in the configuration selected for the Worker. It SHALL preserve other settings, comments, and file permissions and leave unreadable, malformed, or unchanged files untouched.

#### Scenario: Name a machine before Node enrollment

- **WHEN** an unregistered user accepts the OS default or enters a name
- **THEN** setup saves the choice in the implicit `worker.toml` before showing the existing `node add` guidance
- **AND** the Worker publishes the name when it first connects with the new enrollment

#### Scenario: Linux setup has no user service manager

- **WHEN** the Linux user service manager is unavailable and there is no saved service or unit definition
- **THEN** setup can save the name in the implicit Worker configuration and continue installing the selected agent integrations
- **AND** setup still requires verification of an existing managed service

#### Scenario: Rename an existing machine

- **WHEN** full setup saves a different name for an existing Worker
- **THEN** the result shows the saved name and the existing restart step needed to publish it
- **AND** setup keeps the current Node and seats and does not restart the Worker to publish a name
