## ADDED Requirements

### Requirement: Authorize Codex Members only through an owned launch

On every operating system, Azami SHALL grant Codex Member authority only
through an Azami-owned launch. Current Member checks SHALL use the launch's
verified observation and placement, including when the caller supplies an
explicit selector. A stock Codex terminal SHALL have no Member read or
write access.

#### Scenario: A stock Codex seat still exists at activation

- **WHEN** an independently launched Codex TUI has a saved seat or reports an old session through a hook
- **THEN** Azami refuses Member operations and does not select it for a new seat
- **AND** the user's existing terminal and conversation stay available for ordinary use

### Requirement: Invalidate the exact launch at the authorization boundary

The opaque seat identity SHALL include a nonreusable launch generation.
Exit, replacement or loss of the verified connection SHALL invalidate
that launch. Azami SHALL check it after Prepare, before local dispatch
and before returning protected Task data. The Server SHALL use current
observation and placement at Ledger write admission.

#### Scenario: The same native ID appears again

- **WHEN** a replacement launch returns the same provider conversation ID or an old notification arrives late
- **THEN** the old seat remains invalid and a fresh explicit placement is required

#### Scenario: A prepared Member loses the connection

- **GIVEN** a read or Result was prepared for a launch
- **WHEN** the launch is lost before the client returns the read or sends Execute
- **THEN** no Task content reaches the caller and no Result Execute is dispatched by the invalidated launch

#### Scenario: Withdrawal wins before write admission

- **GIVEN** a Result Execute was sent and is waiting to be admitted inside the Ledger write
- **WHEN** the Server observes the launch withdrawal before admission
- **THEN** admission rejects it and the Ledger records no Report or command effect
