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

#### Scenario: Complete a Task manually

- **WHEN** a standard Windows user enrolls from an empty profile and a coordinator in a separate terminal seats that Member and creates a Task
- **THEN** the Member can list that Task and write a Result, and the coordinator can read the Result and close the Task
- **AND** automatic Delivery is deferred as Worker-incompatible without reserving an offer, issuing an input permit, sending input, or recording a Receipt

#### Scenario: A compatible-version peer lacks a required capability

- **WHEN** an approved-code Worker enrollment or manual seat operation finds the required capability missing
- **THEN** the CLI returns the existing typed refusal for the affected operation, with exit 13 and `retry_safe: false`
- **AND** the client makes no protected-state change or enrollment, observation, or Member command dispatch for the refused operation after capability discovery

#### Scenario: Refuse stale or out-of-scope seat evidence

- **WHEN** the endpoint belongs to another logon, or the pane, process, session or seat no longer matches the current verified binding
- **THEN** Azami denies the command before the requested effect
- **AND** the caller receives guidance about the unavailable or rejected binding

#### Scenario: Reject a live identity that has been replaced

- **WHEN** Codex changes threads without changing PID, an old signal is replayed, an observation belongs to the adjacent pane, or the same account starts a new logon
- **THEN** the existing seat cannot inherit those observations as fresh evidence for its old session

### Requirement: Negotiate only manual Windows Worker capabilities

For observation, a manual-only Worker SHALL advertise
`worker.connection-generation` and `worker.observations` only. It SHALL omit
`worker.delivery-offers`, `worker.delivery-input`,
`worker.delivery-receipts`, and other automatic-Delivery capabilities.
The Server SHALL defer automatic Delivery before offer reservation.
Manual Task work SHALL remain available without a Delivery Receipt.

#### Scenario: The coordinator creates a Task for a manual Worker

- **WHEN** the connected Worker advertises only the manual Worker capabilities
- **THEN** the Server retains the Task and defers automatic Delivery with the existing Worker incompatibility reason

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

- **WHEN** a target process or its session changes at input, or the Worker suspends after admission and resumes after its permit expired
- **THEN** the old and replacement sessions receive zero input for that attempt and no Receipt is recorded

#### Scenario: Hold an outcome that may have applied input

- **WHEN** the Worker loses confirmation and cannot determine whether input occurred
- **THEN** the Delivery remains indeterminate pending Receipt or reconciliation
- **AND** the Worker does not resend the input or switch to another route
