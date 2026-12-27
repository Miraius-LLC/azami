## ADDED Requirements

### Requirement: Windows Worker login startup

An enrolled Windows user SHALL be able to manage the Worker's automatic
interactive login startup with `azami worker install`, `status`, `restart`
and `uninstall`. The installation SHALL use a single limited login task
scoped to the installing user and SHALL reuse the user's existing Worker
configuration, enrollment and trust. Azami SHALL verify ownership before
changing a registration or controlling a running instance.

#### Scenario: Install and sign in again

- **WHEN** an enrolled user installs the Worker in an interactive session
- **THEN** Azami registers and starts its limited user task
- **AND** after a fresh interactive sign-in the task starts the Worker and
  it can connect using the saved enrollment and trust
- **AND** the login Worker and its background discovery commands do not
  open a terminal window
- **AND** repeated installation with the same settings leaves one task and
  at most one managed instance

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
- **AND** enrollment, trust, configuration and logs remain available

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
