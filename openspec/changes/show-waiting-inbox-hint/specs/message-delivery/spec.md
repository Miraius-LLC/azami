## ADDED Requirements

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
