## ADDED Requirements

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
- **AND** if observation of a known dedicated launch times out, the previous thread report does not complete the waiting seat
- **AND** if input may already have been sent, it retains the uncertain outcome and reconciles that attempt without another input

### Requirement: Own the lifetime of a dedicated Codex launch

On Unix hosts that support the terminal integration, `azami agent create
codex` SHALL launch a dedicated local App Server and its foreground TUI.
The command SHALL use a private listener unique to the launch. It SHALL
clean up its processes and listener when the TUI exits or either Azami
launch process is stopped. An ordinary terminal SHALL be sufficient to
start the command.

#### Scenario: A launch is interrupted before the TUI is ready

- **WHEN** the launcher or guardian exits while the listener is starting
- **THEN** the surviving owner stops the launched processes and removes the private listener

#### Scenario: The guardian exits while the TUI is open

- **WHEN** the guardian is stopped after the TUI starts
- **THEN** the launcher stops the process group and restores its terminal
