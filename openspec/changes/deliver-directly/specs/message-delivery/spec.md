## ADDED Requirements

### Requirement: Explain window availability in the recorded Message response

For a recorded, unoffered Message, the human-readable response SHALL identify a missing seated window only when the connected direct-capable Worker's current observation has no matching window. Otherwise it SHALL retain an unconfirmed waiting explanation and the existing lookup command. An offline Worker, unavailable observation, or ambiguous window MUST NOT be presented as a missing window. Neither explanation changes the Message's delivery state or adds time to the response.

#### Scenario: Distinguish a missing window from an observation gap

- **WHEN** a current observation no longer contains the seated window
- **THEN** the write response and subsequent missing-window notice say the window cannot be found and the original Message is pending
- **AND** a live window, duplicate identity, or unavailable observation does not produce the missing-window message

## MODIFIED Requirements

### Requirement: Surface readable Messages awaiting conversation input

A successful human-readable Member command using a verified Formation
preparation, including a coordinator command, SHALL append at most one localized waiting-Message hint to
standard error. It SHALL use an existing response and point to the
verified Member's inbox history.

#### Scenario: Read two waiting Messages during a turn

- **WHEN** a verified Member runs a human-readable command while two
  Messages wait for input into that Member's active conversation
- **THEN** its final standard error line reports two waiting Messages
  and points to `azami message read --history`
- **AND** the suggested command can read both bodies before the turn ends

#### Scenario: Decide which items count

- **WHEN** delivery is still waiting for input, including queue acceptance
  without pickup or an unconfirmed input outcome
- **THEN** a readable Message for this Member counts once
- **AND** confirmed input, expired bodies and Tasks do not count

#### Scenario: No human hint is due

- **WHEN** a Member runs a command with no readable waiting Messages, or
  runs it in JSON mode
- **THEN** the hint is absent and the normal command output is unchanged

#### Scenario: Match a read Message to its later input

- **WHEN** the Member reads a waiting Message through the suggested
  history command and it later enters the conversation
- **THEN** the two presentations identify the same Message with the
  same short reference during ordinary delivery
- **AND** the history read does not acknowledge or withdraw the delivery

#### Scenario: Locate the waiting Messages in history

- **WHEN** the verified recipient opens human-readable Message history
- **THEN** the existing row for each readable Message awaiting window input carries a localized unconfirmed-delivery marker
- **AND** opening history preserves the delivery status and the existing final hint
- **AND** the marker is absent for nonwaiting or expired Messages, exact reads, and JSON
