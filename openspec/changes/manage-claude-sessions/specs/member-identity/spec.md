## MODIFIED Requirements

### Requirement: Guide a missing Member observation

When the CLI cannot find a verifiable pane and agent session in a selected
Herdr observation, it SHALL explain how to compare the Worker socket with
the intended Herdr session. For an Azami-managed session, the CLI SHALL
explain which local launch evidence is missing and how to inspect it.
A missing observation alone SHALL NOT be reported as proof of a different
Herdr session.

#### Scenario: Member observation is missing

- **WHEN** Member verification reports a missing Herdr observation
- **THEN** the localized diagnostic directs the user to compare the socket shown by `azami worker status` with the intended Herdr session
- **AND** the getting-started guide explains how to proceed if the sockets differ or match

#### Scenario: Managed context is missing proof

- **WHEN** the CLI is invoked with managed context and the enrolled Worker cannot verify its live launch
- **THEN** the CLI explains how to inspect Worker or parent state
- **AND** it does not fall back to a Herdr seat or Operator authority

## ADDED Requirements

### Requirement: Resolve a verified managed session without a terminal adapter

The CLI and Worker SHALL resolve an Azami-managed session from the same
live launch evidence whether or not the terminal host has its own
observation. A process or session identifier supplied as a selector SHALL
NOT grant Member authority. The Server SHALL apply its existing Node,
Team, Member, binding, and placement checks.

#### Scenario: Verify a managed Member without Herdr observations

- **WHEN** a verified managed Claude Code launch has been seated and Herdr observations and CLI Herdr context are absent
- **THEN** the launch can invoke the existing seated Member commands using the enrolled Worker

#### Scenario: Reject copied managed context

- **WHEN** a different process copies a managed target hint or native session ID
- **THEN** it cannot authenticate as the Member of the verified launch
