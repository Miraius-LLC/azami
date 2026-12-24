## ADDED Requirements

### Requirement: Publish a fresh managed Codex conversation before human input

Azami SHALL use a dedicated App Server for a fresh interactive Codex launch
without an explicit placement on an ordinary macOS or Linux terminal. Before
publishing a conversation, it SHALL verify the local launch processes, the
dedicated listener peer and the unique selectable conversation.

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
