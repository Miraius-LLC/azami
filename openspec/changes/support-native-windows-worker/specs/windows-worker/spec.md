## Purpose

Support native Worker enrollment and Task completion from an authorized
Windows Member seat while preserving existing authorization and Delivery
guarantees.

## ADDED Requirements

### Requirement: Enroll and restart a native Windows Worker

On Windows 11 x64 under a standard user account, Azami SHALL support
approved-code enrollment over HTTPS and foreground Worker restart. It SHALL
store the Worker bearer in Windows Credential Manager under its origin and
Worker scope. Pending enrollment state, private CA material, and later Receipt
queue files SHALL use protected LocalAppData storage. Updates of protected
files SHALL preserve a complete recoverable state if interrupted.

#### Scenario: Reopen a saved enrollment

- **WHEN** the user enrolls with an approved code and starts the Worker again after signing out and back in
- **THEN** the Worker uses the saved enrollment and reconnects as the same Node
- **AND** it validates the server name and limits private CA trust to the configured origin

#### Scenario: Resume an interrupted protected write

- **WHEN** enrollment is interrupted between the pending state and the saved credential or origin update
- **THEN** the user can recover the existing enrollment through the supported recovery flow
- **AND** the Worker never uses an incomplete or unprotected record

### Requirement: Authorize manual work from a Windows Member seat

Azami SHALL support manual Task listing and Result writing from an authorized
Codex session in native Herdr. Local IPC SHALL use a verified local endpoint
in the same Windows logon. Azami SHALL verify the live pane, process and
provider session and use the existing current-seat authorization flow.
A manual-only Worker SHALL withhold automatic input and SHALL NOT record a
Delivery Receipt for manual completion.

#### Scenario: Complete a Task manually

- **WHEN** an authorized Windows Member reads an assigned Task and writes a Result through the existing commands
- **THEN** the coordinator can read that Result and close the Task
- **AND** the documented workflow treats the Result as the outcome of manual work and displays no Delivery Receipt

#### Scenario: Refuse stale or out-of-scope seat evidence

- **WHEN** the endpoint belongs to another logon, or the pane, process, session or seat no longer matches the current verified binding
- **THEN** Azami denies the command before the requested effect
- **AND** the caller receives guidance about the unavailable or rejected binding

### Requirement: Gate Windows automatic input on a verified session

Azami SHALL advertise automatic input on Windows only when the available
route can reject a changed live process or provider session before it applies
input. It SHALL require an unexpired single-use permit that counts time
spent suspended and correlate the existing Receipt with the admitted
Delivery and live provider session.

#### Scenario: Complete one automatic Delivery

- **WHEN** the verified route is available and the authorized Delivery reaches its intended provider session
- **THEN** the matching provider event produces one correlated Receipt
- **AND** queued or repeated Receipt submission across a disconnect or restart preserves one recorded Receipt for the event

#### Scenario: Reject a changed target before input

- **WHEN** a target process or its session changes at input, or the permit expires during suspend
- **THEN** the stale input has no effect on the old or replacement session

#### Scenario: Hold an outcome that may have applied input

- **WHEN** the Worker loses confirmation and cannot determine whether input occurred
- **THEN** the Delivery remains indeterminate pending Receipt or reconciliation
- **AND** the Worker does not resend the input or switch to another route
