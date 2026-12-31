# direct-delivery Specification

## Purpose

Deliver to a verified local agent conversation and keep authority tied to the current launch and seat.

## Requirements

### Requirement: Verify the dedicated Codex listener independently of a plugin

The Worker SHALL recognize verified fresh and explicitly resumed dedicated
Codex launches in an ordinary terminal. The Worker SHALL match the controlling terminal,
launch generation, listener peer and loaded thread before offering the
native route to that conversation.

#### Scenario: A busy native launch accepts a Message and records its Receipt

- **WHEN** the verified dedicated server owns the seated Codex thread and
  that thread has an active regular turn
- **THEN** the Worker SHALL use the existing steer route and accept the
  resulting Receipt for the original Delivery
- **AND** another window SHALL receive no copy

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

#### Scenario: The first Task reaches a fresh dedicated Codex window

- **WHEN** the terminal plugin identifies the foreground TUI and its dedicated
  App Server as children of the same Azami launcher
- **AND** the Worker verifies the listener peer, process generation and a
  single loaded conversation in that window before its first turn
- **THEN** the Worker SHALL publish the conversation on the existing target
  so that the Server can deliver the first Task through that listener
- **AND** the Worker SHALL check on the input connection, immediately before
  sending, that the expected thread is still the only selectable conversation
- **AND** the Worker SHALL NOT use terminal input or the shared App Server
  for that delivery

#### Scenario: A window uses existing delivery

- **WHEN** the verified window uses no dedicated launcher
- **THEN** the Worker SHALL keep its existing native route without requesting foreground process information for dedicated discovery

#### Scenario: The dedicated conversation cannot be established

- **WHEN** a dedicated window has a previous plugin report and the current
  listener probe times out, is unavailable, belongs to another process or thread, or finds multiple selectable conversations
- **THEN** the Worker SHALL report the window without a verified conversation so a pending seat cannot attach or fall back to unverified terminal first input, and SHALL report non-submission without submitting input through a different listener
- **AND** if input may already have been sent, the Worker SHALL retain the uncertain outcome and reconcile that attempt without sending again

#### Scenario: One of several loaded Codex conversations closes

- **WHEN** a verified dedicated listener with multiple selectable conversations reports that a thread closed
- **THEN** the Worker SHALL recheck the loaded conversation inventory and ignore late replies from earlier inventory requests so the current inventory determines readiness
- **AND** the notification alone SHALL NOT authorize input
- **AND** the Worker SHALL publish a verified conversation only when the existing window, listener, and sole-conversation checks pass

### Requirement: Publish a fresh managed Codex conversation before human input

Azami SHALL use a dedicated App Server for a fresh interactive Codex launch
without an explicit placement on an ordinary macOS or Linux terminal. Before
publishing a conversation, it SHALL verify the local launch processes, the
dedicated listener peer and the unique selectable conversation.

#### Scenario: Use the standard Codex interface in an ordinary terminal

- **WHEN** a user runs an interactive `azami agent create codex` without arguments on macOS or Linux
- **THEN** Azami SHALL open the standard Codex interface connected to the dedicated App Server
- **AND** Azami SHALL leave interactive input and approval handling to Codex
- **AND** Azami SHALL provide Task listing and Result submission through the seated CLI without injecting the `task_list` or `task_result` MCP tools

#### Scenario: Keep the input field available in a managed Codex window

- **WHEN** Azami opens or resumes a managed Codex TUI
- **THEN** the TUI SHALL suppress the rate-limit model switch prompt by default
- **AND** explicit Codex CLI overrides SHALL take precedence and Azami SHALL leave the user configuration file untouched

#### Scenario: Open the dedicated Codex window before the Worker

- **GIVEN** the terminal adapter is explicitly registered and enabled
- **WHEN** an interactive dedicated Codex launch starts in a verified adapter window before the Worker starts
- **THEN** Azami SHALL select the listener for that window
- **AND** the Worker SHALL be able to verify and publish the same window and conversation after it starts

#### Scenario: The first Task reaches a fresh ordinary-terminal Codex window

- **WHEN** a fresh ordinary-terminal Codex conversation is verified and seated without a human prompt
- **THEN** the first Task SHALL reach that conversation once through the dedicated listener with a receipt for the original Delivery

#### Scenario: The conversation cannot be verified

- **WHEN** the dedicated listener does not establish a unique conversation for the verified launch
- **THEN** Azami SHALL withhold the conversation without ending the running TUI

#### Scenario: The same dedicated TUI changes its conversation

- **WHEN** the dedicated listener establishes a different unique selectable conversation
- **THEN** Azami SHALL publish that conversation at the same terminal target
- **AND** Azami SHALL preserve the existing seat binding and SHALL NOT submit an offer for the previous conversation to the new conversation

#### Scenario: The dedicated App Server writes diagnostics

- **WHEN** the App Server writes to standard error
- **THEN** Azami SHALL write the diagnostics to the private launch directory without writing them to the terminal display

#### Scenario: The dedicated App Server fails

- **WHEN** the dedicated App Server fails during startup or while the Codex interface is running
- **THEN** Azami SHALL restore the terminal before reporting the failed stage, exit status, and next step
- **AND** Azami SHALL report a diagnostic path only when it saves the latest failed launch's file with owner-only read and write access
- **AND** Azami SHALL clean up the temporary launch files even if it cannot save the diagnostic

### Requirement: Notify the sender when a native socket handoff has no confirmed start

The Server SHALL preserve the original native socket handoff and notify the Message sender, Report author, or Task coordinator once when the receiving process has verifiably exited and the Hook retry grace period ends without a matching start Receipt. The notice SHALL identify the original Delivery and explain how to check the original conversation before sending again. The Server SHALL NOT automatically resubmit the original input.

#### Scenario: The original process is alive or its state is unknown

- **WHEN** the receiving process remains alive, switches conversations, or cannot be checked
- **THEN** the Server does not record a notice solely because time has passed

#### Scenario: The original process verifiably exits

- **WHEN** the exact process generation that accepted the handoff has verifiably exited
- **THEN** a matching start Receipt during the Hook retry grace period prevents the notice
- **AND** if the Worker still has pending Receipts, the exit check waits up to another 60 seconds for them to drain
- **AND** without a matching start Receipt the Server preserves the handoff and records one start-unconfirmed notice
- **AND** a restart or uncertain commit response does not duplicate the notice
- **AND** a valid late Receipt still settles the original Delivery and suppresses any notice that has not been offered

#### Scenario: A Report has no confirmed start

- **WHEN** the original coordinator’s conversation accepted the Report but its process exited before a matching start Receipt
- **THEN** the notice tells the Report author that the Report remains in Task history and the coordinator’s start could not be confirmed

#### Scenario: A different delivery route records its outcome

- **WHEN** a non-socket delivery or an owned launch records its outcome
- **THEN** this requirement does not change its outcome or trigger a notice

### Requirement: Stop reconciling expired owned start-unconfirmed notices

The Worker SHALL stop read-only delivery checks for an owned start-unconfirmed notice at its stored retention deadline.

#### Scenario: The outcome of an owned notice submission is uncertain

- **WHEN** an owned conversation may have accepted a start-unconfirmed notice and the result is uncertain
- **THEN** the Worker SHALL check delivery without entering the notice again
- **AND** the Worker SHALL finish the local attempt when the notice deadline passes

### Requirement: Apply explicit Codex configuration to the dedicated App Server

Azami SHALL pass explicit Codex configuration overrides to both the
dedicated App Server and the TUI for managed launches and resumes. It
SHALL preserve user override order and leave Codex configuration files
untouched.

#### Scenario: Resume with explicit configuration

- **WHEN** a user supplies Codex `-c` or `--config` overrides to a managed resume
- **THEN** the dedicated App Server and TUI SHALL receive the explicit overrides in order
- **AND** trailing positional text after the Codex argument separator SHALL remain positional

### Requirement: Preserve native window evidence during a conversation probe failure

A temporary failure to verify the conversation SHALL leave the previously verified native window visible as unverified while its terminal and process instance still match. Input SHALL require fresh conversation verification.

#### Scenario: A native listener stops answering temporarily

- **GIVEN** a native window was verified and its terminal and process instance remain live
- **WHEN** its conversation probe does not return in time
- **THEN** the Worker retains the window without advertising it as verified for input
