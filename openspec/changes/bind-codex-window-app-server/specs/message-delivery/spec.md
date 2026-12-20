## ADDED Requirements

### Requirement: Select a dedicated Codex endpoint for a verified Herdr window

The Worker SHALL address a dedicated Codex listener only when the
observed Herdr window, live Codex client, local socket peer and target
thread agree. The existing Member authority and input checks SHALL apply.

#### Scenario: A Message reaches a working dedicated Codex window

- **WHEN** a Message targets the verified thread of a dedicated Codex window with a steerable active turn
- **THEN** the Worker sends the Message through that window's listener using the existing steer rules
- **AND** another window receives no copy

#### Scenario: A window uses existing delivery

- **WHEN** the verified window uses no dedicated launcher
- **THEN** the Worker keeps its existing native route

#### Scenario: The dedicated listener cannot be confirmed

- **WHEN** the dedicated listener is unavailable or belongs to another process or thread
- **THEN** the Worker reports non-submission and submits no input through a different listener
- **AND** if input may already have been sent, it retains the uncertain outcome and reconciles that attempt without another input
