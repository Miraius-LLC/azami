## MODIFIED Requirements

### Requirement: Select a dedicated Codex endpoint for a verified Herdr window

The Worker SHALL address a dedicated Codex listener only when the
observed Herdr window, live Codex client, local socket peer and target
thread agree. Immediately before submitting input, the Worker SHALL
verify on the submitting connection that the expected thread is the sole
selectable loaded conversation. The existing Member authority and input
checks SHALL apply.

#### Scenario: A Message reaches a working dedicated Codex window

- **WHEN** a Message targets the verified thread of a dedicated Codex window with a steerable active turn
- **THEN** the Worker sends the Message through that window's listener using the existing steer rules
- **AND** another window receives no copy

#### Scenario: A pending Task reaches a newly launched dedicated window

- **WHEN** a Member seat is waiting for a conversation and the same Herdr window starts a verified dedicated Codex launch
- **AND** that listener exposes one selectable loaded thread before its first turn
- **THEN** the Worker publishes that thread for the existing seat and sends the pending Task through the verified listener
- **AND** the Worker does not switch listeners or type into the pane to start the Task

#### Scenario: A window uses existing delivery

- **WHEN** the verified window uses no dedicated launcher
- **THEN** the Worker keeps its existing native route without requesting foreground process information for dedicated discovery

#### Scenario: The dedicated listener cannot be confirmed

- **WHEN** the dedicated listener is unavailable, belongs to another process or thread, or has more than one selectable conversation
- **THEN** the Worker reports non-submission and submits no input through a different listener
- **AND** the dedicated window does not qualify for terminal first input without a verified conversation
- **AND** if observation of a known dedicated launch times out, the previous thread report does not complete the waiting seat
- **AND** if input may already have been sent, it retains the uncertain outcome and reconciles that attempt without another input

#### Scenario: One of several loaded Codex conversations closes

- **WHEN** multiple selectable conversations prevent the Worker from verifying the thread of a dedicated Codex window
- **AND** the same verified listener reports that a thread closed
- **THEN** the Worker rechecks the listener's loaded conversation inventory through the existing observation path
- **AND** the notification alone does not authorize input
- **AND** the Worker publishes a verified conversation only when the existing window, listener and sole-conversation checks pass

#### Scenario: An earlier inventory reply arrives during the recheck

- **WHEN** a late reply to an earlier Codex inventory request arrives on the same listener while the Worker is rechecking readiness
- **THEN** the Worker does not use the earlier reply to complete the current inventory
- **AND** the current inventory still determines whether the expected conversation is ready
