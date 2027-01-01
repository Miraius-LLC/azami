## ADDED Requirements

### Requirement: Windows Worker login startup

On Windows 11 24H2 or later, Azami SHALL verify ownership of a single
limited login task for the current user before changing it or controlling
the Worker. Use
`azami node add SERVER` and setup to register, `azami node show` to inspect,
`azami worker restart` to restart, and `azami node delete` to remove it.
Registration SHALL reuse the user's Worker configuration, enrollment and trust.

#### Scenario: Install and sign in again

- **WHEN** an enrolled user installs the Worker in an interactive session
- **THEN** Azami registers and starts its limited user task
- **AND** after a fresh interactive sign-in the task starts the Worker and
  it can connect using the saved enrollment and trust
- **AND** the login Worker and its background discovery commands do not
  open a terminal window
- **AND** repeated installation with the same settings leaves one task and
  at most one managed instance

#### Scenario: Run at normal priority

- **WHEN** Azami registers the login task
- **THEN** the task has Task Scheduler priority 4, whose CPU, I/O and memory
  priorities are all normal
- **AND** a task registered by an earlier build at another priority is still
  accepted and is updated once the next time Azami starts it
- **AND** if Task Scheduler refuses the update, the Worker starts at its earlier
  priority and the next start tries the update again
- **AND** a running or foreign task is not updated

#### Scenario: Report an installed Worker that has yet to connect

- **WHEN** the task is registered and the Worker is stopped, starting or
  disconnected
- **THEN** status distinguishes the registration, verified process and Server
  connection state
- **AND** a stale process record or the scheduler's running state alone does
  not report a connected Worker

#### Scenario: Restart and uninstall a verified Worker

- **WHEN** the owner restarts or uninstalls a running managed Worker
- **THEN** Azami requests cooperative shutdown and verifies exit within a
  bounded operation
- **AND** restart launches one replacement while uninstall removes the login task
- **AND** restart preserves enrollment, trust, configuration and logs
- **AND** `azami node delete` removes the selected local credential and preserves trust, configuration and logs

#### Scenario: Ownership or shutdown cannot be verified

- **WHEN** the existing task or process conflicts with the recorded
  installation, or the managed process does not exit by the deadline
- **THEN** Azami reports the reason and does not replace the unverified
  registration, force-stop the process or start another Worker

### Requirement: Document the Windows Worker login workflow

The Windows getting-started instructions SHALL explain enrollment, private CA
trust when required, installation and automatic startup after sign-in, how to
check the running Worker and its connection, and how to restart or uninstall it.

#### Scenario: Follow the Windows instructions

- **WHEN** a Windows user follows the Worker getting-started instructions
- **THEN** the user can enroll and control the login Worker using Azami commands
