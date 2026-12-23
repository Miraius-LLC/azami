## Purpose

Support native Worker enrollment and Task completion from an authorized
Windows Member seat while preserving existing authorization and Delivery
guarantees.

## ADDED Requirements

### Requirement: Enroll and restart a native Windows Worker

On Windows 11 x64 under a standard user account, Azami SHALL support
approved-code enrollment over HTTPS and foreground Worker restart. It SHALL
store the Worker bearer in Windows Credential Manager under its origin and
Worker scope. Pending enrollment state and private CA material SHALL use
protected LocalAppData storage. Updates of protected
files SHALL preserve a complete recoverable state if interrupted.

#### Scenario: Initialize protected storage from an elevated shell

- **WHEN** a Windows user first writes protected state and the creating token defaults new objects to the Administrators group
- **THEN** Azami assigns newly created protected directories and files to the token's user before publishing them or writing protected content
- **AND** Azami continues to reject existing entries whose owner is not that user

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
Azami-owned Codex conversation in a native Herdr pane. Local IPC SHALL use a verified local endpoint
in the same Windows logon. Azami SHALL verify the live pane, process and
provider thread returned by the owned App Server stdio connection and use
the existing current-seat authorization flow.

#### Scenario: Complete a Task manually

- **WHEN** a standard Windows user enrolls from an empty profile and a coordinator in a separate terminal seats that Member and creates a Task
- **THEN** the Member can list that Task and write a Result, and the coordinator can read the Result and close the Task
- **AND** automatic Delivery is deferred as Worker-incompatible without reserving an offer, issuing an input permit, sending input, or recording a Receipt

#### Scenario: Enrollment capability is missing

- **WHEN** the Server lacks either `auth.code-enrollment` or `worker.enrollment-inspection`
- **THEN** Windows Worker code enrollment refuses before Start, Resume, Complete, or persisting a new pending attempt
- **AND** any existing pending record stays intact

#### Scenario: A compatible-version peer lacks a required capability

- **WHEN** an approved-code Worker enrollment or manual seat operation finds the required capability missing
- **THEN** the CLI returns the existing typed refusal for the affected operation, with exit 13 and `retry_safe: false`
- **AND** the client makes no protected-state change or enrollment, observation, or Member command dispatch for the refused operation after capability discovery

#### Scenario: Refuse stale or out-of-scope seat evidence

- **WHEN** a live endpoint belongs to another logon of the same account or another user, or the pane, process, session or seat no longer matches the current verified binding
- **THEN** Azami denies the command before the requested effect
- **AND** the caller receives guidance about the unavailable or rejected binding

#### Scenario: Reject a live identity that has been replaced

- **WHEN** the owned connection closes, a new launch reuses the thread ID, a signal arrives late, the pane changes, or the same account starts a new logon
- **THEN** the existing seat cannot inherit those observations as fresh evidence for its old launch

#### Scenario: Qualify the WinGet package

- **WHEN** the release candidate installs or upgrades on Windows under a standard user
- **THEN** the installed owned Codex client passes the picker and Task-to-Result workflow before publication

### Requirement: Negotiate only manual Windows Worker capabilities

For manual seating, the Worker SHALL negotiate
`worker.connection-generation`, `worker.observations` and the shared
owned-launch capability. It SHALL omit
`worker.delivery-offers`, `worker.delivery-input`,
`worker.delivery-receipts`, and other automatic-Delivery capabilities.
The Server SHALL defer automatic Delivery before offer reservation.
Manual Task work SHALL remain available without a Delivery Receipt.

#### Scenario: The coordinator creates a Task for a manual Worker

- **WHEN** the connected Worker advertises only the manual Worker capabilities
- **THEN** the Server retains the Task and defers automatic Delivery with the existing Worker incompatibility reason
