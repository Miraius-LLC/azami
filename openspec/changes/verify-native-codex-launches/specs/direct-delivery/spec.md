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

#### Scenario: Independent Workers share one OS account

- **WHEN** two Workers on the same OS account use separate runtime
  endpoints, credential directories and Server origins
- **THEN** each Worker SHALL publish only the Codex launches in its own
  local scope, and Member commands and Receipt hooks SHALL verify
  dedicated launches within that same scope

#### Scenario: Ordinary HandOff targets a dedicated Codex launch

- **WHEN** an ordinary HandOff targets a verified dedicated Codex
  listener while the shared App Server has the same thread ID loaded
- **THEN** the Worker SHALL submit only through the dedicated listener
- **AND** when its ownership can no longer be verified, the Worker SHALL
  defer input without using the shared App Server
