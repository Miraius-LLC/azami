## ADDED Requirements

### Requirement: Verify the dedicated Codex listener independently of a plugin

The Worker SHALL recognize a verified, explicitly resumed Codex launch in
an ordinary terminal. The Worker SHALL match the controlling terminal,
launch generation, listener peer and loaded thread before offering the
native route to that conversation.

#### Scenario: A busy native launch accepts a Message and records its Receipt

- **WHEN** the verified dedicated server owns the seated Codex thread and
  that thread has an active regular turn
- **THEN** the Worker SHALL use the existing steer route and accept the
  resulting Receipt for the original Delivery

#### Scenario: Launch evidence is missing, ambiguous or changed

- **WHEN** the launch has ended or the listener, terminal or thread can
  no longer be verified
- **THEN** the Worker SHALL withhold that dedicated route and SHALL NOT
  send the body to another conversation

#### Scenario: A terminal plugin already observes the launch

- **WHEN** the same launch is exposed by a terminal plugin
- **THEN** the Worker SHALL preserve the existing plugin-observed target
  and SHALL NOT advertise an extra target for that launch
