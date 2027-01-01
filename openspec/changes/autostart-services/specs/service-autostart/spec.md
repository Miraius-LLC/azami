## Purpose

Provide an explicit owned boot/session service lifecycle for Azami server and Worker without taking over custom deployments or deleting deployment state.

## ADDED Requirements

### Requirement: Expose independently shippable service actions

The CLI SHALL expose macOS and Linux Worker login registration, inspection,
restart and removal through `node add SERVER`, `node show`, `worker restart`
and `node delete`. Proposed Linux and macOS Server service actions have
separate platform qualification. Existing foreground start and Server
inspection SHALL retain their contracts. Help SHALL NOT advertise
unsupported service actions.

#### Scenario: Install only the first Worker stage

- **WHEN** only the macOS Worker stage is shipped
- **THEN** macOS Worker lifecycle actions work without server service support
- **AND** hooks installation remains a separate operation

### Requirement: Own only explicit service registration

Server installation SHALL default to Linux user units with linger or macOS LaunchDaemons running as the installing non-root user. --at-login SHALL select session scope explicitly. Worker SHALL remain session-scoped. Installation SHALL reject foreign or edited definitions and keep identical installs idempotent. Privileged macOS OS actions SHALL be shown for user execution, never sudo of the entire Azami CLI.

#### Scenario: Missing manager or conflicting definition

- **WHEN** the user manager is unavailable or a service definition cannot be verified as unchanged and owned
- **THEN** the operation fails with actionable typed guidance without replacing files or stopping foreign processes

#### Scenario: A Worker service directory is writable by other users

- **WHEN** Worker install or status rejects an owned service-path ancestor with group or other write permission
- **THEN** the CLI SHALL identify the rejected directory and suggest removing write permissions without granting read or traversal access

#### Scenario: A Linux Worker configuration ancestor owned by another user is unsafe

- **WHEN** Worker install or status rejects an ancestor outside HOME that the caller does not own
- **THEN** the CLI SHALL identify that directory and direct the caller to the administrator or a trusted absolute `XDG_CONFIG_HOME`

#### Scenario: Worker state allows access by other users

- **WHEN** Worker install or status rejects the caller's Worker state directory for group or other permissions
- **THEN** the CLI SHALL identify the directory and explain that it needs owner-only access, mode `0700`

#### Scenario: Repeat installation

- **WHEN** an identical owned service is already installed
- **THEN** install reports its current state without restarting it

### Requirement: Preserve deployment configuration and path meaning

Install SHALL resolve config, executable and working-directory defaults with optional overrides, display all three before changes, and preserve relative SQLite resolution. Ambiguous paths SHALL fail with the needed override before creating data. It SHALL reject unsafe configuration permissions and exclude secrets and inherited application overrides from generated service definitions. It SHALL NOT migrate, relocate or delete deployment data.

#### Scenario: Install a relative SQLite deployment

- **WHEN** a protected configuration uses a relative SQLite URL
- **THEN** service launch resolves it against the installed working directory just as the foreground deployment does
- **AND** unit/plist and ownership metadata contain no token or database URL

### Requirement: Bound recovery and distinguish readiness

Linux managed server launches SHALL exclude typed port, migration and configuration exit codes from restart and bound other failure restarts to four starts per 300 seconds with a five-second delay. No prior-readiness gate SHALL apply. macOS server SHALL start at boot and macOS Worker at login, both without automatic respawn. Status SHALL distinguish registration, process, readiness and platform recovery limits. Explicit migration SHALL remain a user action.

#### Scenario: Port collision or migration requirement

- **WHEN** the server exits because a port is occupied or migration/configuration needs intervention
- **THEN** it remains failed without a restart loop
- **AND** the existing listener is untouched and recovery requires deliberate user action

### Requirement: Preserve graceful shutdown and data

Restart/uninstall SHALL request graceful termination and confirm exit before starting a replacement or completing removal. On stop timeout they SHALL report uncertainty without requesting force-kill escalation. Uninstall SHALL remove only verified owned registration and retain config, Ledger, credentials and logs.

#### Scenario: Stop while a write is in flight

- **WHEN** the owned server is stopped during a write
- **THEN** the existing drain and transaction contracts apply
- **AND** verification finds committed or rolled-back data, not a partially applied write
- **AND** a timeout starts no replacement and does not claim removal succeeded

### Requirement: Retain executable intent and running identity

Service launch SHALL use the explicitly selected absolute executable entry without freezing a symlink target or falling back to PATH. Status SHALL distinguish selected-file identity from running-build evidence tied to the process instance, showing unknown when evidence is unavailable. Binary updates SHALL require deliberate restart or reinstall.

#### Scenario: Replace the selected binary

- **WHEN** an installed executable entry now selects a newer build while the old process is running
- **THEN** status does not label that process with the new file's version
- **AND** restart verifies the old process exited before starting the selected build

#### Scenario: Replace the delivery Worker while keeping the supervisor

- **WHEN** the running delivery child has a different build from the service supervisor
- **THEN** text status shows the delivery build first and identifies the supervisor build separately
- **AND** JSON status keeps the supervisor in `running_build` and reports the verified child build in `delivery_build`
- **AND** text status shows the delivery build as unknown when the child identity is unavailable

#### Scenario: Reject an oversized saved receipt socket path

- **WHEN** the saved Worker runtime directory produces a receipt socket path that exceeds the platform limit
- **THEN** starting or restarting the managed Worker reports the path and how to correct the runtime directory
- **AND** restart refuses before stopping the current process

### Requirement: Keep Worker setup separate

Worker installation SHALL reuse existing enrollment, protected credential storage and explicitly configured provider/runtime paths without installing hooks, starting providers or discovering credentials from arbitrary shell environments. User startup SHALL require no manual environment exports after setup.

#### Scenario: Provider appears after login

- **WHEN** the installed Worker starts before its configured provider is available
- **THEN** status reports disconnected or unknown rather than ready
- **AND** existing reconnect behavior can connect when the provider becomes available without re-enrollment

### Requirement: Persist the verified Worker provider endpoint

When creating or recreating a login registration with the Herdr adapter
enabled, Azami SHALL select the endpoint from approved adapter settings,
the deployment file's `worker.provider_socket`, or a discoverable default,
in that order. It SHALL preserve relative path meaning, verify running
Herdr with a read-only request, preview the absolute path, and save that
non-secret path in the owned registration. Later launches SHALL use it
without shell socket exports or secret capture.

#### Scenario: Named session survives a new login environment

- **WHEN** installation selects and verifies the socket of a named Herdr session
- **THEN** the preview identifies that endpoint and the registration saves its path
- **AND** after logout and login without socket environment overrides, the Worker connects to that same session using the saved path

#### Scenario: No usable unambiguous endpoint

- **WHEN** creating or recreating registration and no endpoint is found, the selected endpoint is stale or not Herdr, verification times out, or multiple candidates cannot be disambiguated by existing precedence
- **THEN** install fails before registration and explains selection through the supported settings and retrying `azami node add SERVER`
- **AND** it does not choose an arbitrary session or fall back from an unavailable higher-priority selection

#### Scenario: Repeat installation while Herdr is stopped

- **WHEN** an identical owned registration already exists and Herdr is stopped
- **THEN** install leaves the registration unchanged and reports its current waiting/unavailable state without requiring live Herdr verification

#### Scenario: Connection wait expires after registration

- **WHEN** live verification succeeded and registration completed but the subsequent connection wait times out
- **THEN** install retains the owned registration and reports registered/waiting rather than connected
- **AND** this is distinct from verification failure before registration, which writes no registration

### Requirement: Wait and reconnect at the saved provider path

After installation the Worker SHALL wait and retry with backoff until Herdr becomes available at the saved path or the Worker is stopped. It SHALL reconnect after Herdr restarts at that path, without re-enrollment. Status SHALL expose the saved path and provider availability separately from server connection, and SHALL NOT silently switch endpoints.

#### Scenario: Herdr starts after the Worker

- **WHEN** a new login starts the Worker before Herdr
- **THEN** the Worker remains waiting without a busy loop or manager crash loop
- **AND** it connects when Herdr starts at the saved path without manual environment exports

#### Scenario: Herdr restarts at the same path

- **WHEN** the connected Herdr session stops and restarts at the saved socket path
- **THEN** the Worker reconnects without reinstalling the service or changing credentials

#### Scenario: Herdr moves to a different path

- **WHEN** Herdr now listens at another path and the saved endpoint is unavailable
- **THEN** status shows the saved path and unavailable provider, without claiming a connection failure proves a path change
- **AND** it explains restoring the saved path or selecting the new endpoint in the approved settings and running `azami worker restart`, preserving enrollment and receipts
- **AND** it does not select the new endpoint automatically

### Requirement: Establish and report boot persistence

Install SHALL preview and attempt self-linger without interactive authorization on Linux, stopping with explicit guidance if host policy requires authentication. It SHALL NOT change another user's linger or disable linger on uninstall. Status SHALL report requested scope, effective boot startup, login requirement and linger, using unknown when unavailable. macOS SHALL expose pre-login storage and Keychain limits.

#### Scenario: Self-linger is authorized

- **WHEN** Linux host policy allows the caller to enable their own linger
- **THEN** install enables and verifies it and registers the user service for boot startup without a login

#### Scenario: Administrator action is required

- **WHEN** self-linger is denied or a macOS boot installation needs system-domain registration
- **THEN** install reports the required user-run administrative steps without claiming installation success
- **AND** it offers --at-login without silently selecting it

#### Scenario: Avoid silently creating a different SQLite database

- **WHEN** a relative SQLite target does not exist under the inferred working directory
- **THEN** install stops before registration or database creation and requests --working-directory
- **AND** choosing an explicit directory retains the ordinary server startup policy

### Requirement: Reconcile partial registration and deliberate recovery

Install/uninstall SHALL reconcile verified owned file-only, registration-only and manifest-only states without adopting unknown resources. Completed uninstall SHALL confirm process exit, manager-registration absence and definition-file absence. macOS SHALL use RunAtLoad for initial/boot/login activation and kickstart for a stopped loaded job. Explicit Linux restart SHALL reset only the owned unit's failed state and rate counter.

#### Scenario: Finish interrupted removal

- **WHEN** the manager job was unloaded but its owned definition remains
- **THEN** uninstall removes the verified file or reports pending administrative action
- **AND** success is withheld until file and registration are absent

#### Scenario: Worker recovery fails after plugin removal fails

- **WHEN** disabling a plugin or saving its configuration fails after pausing a running Worker, and restarting that Worker also fails
- **THEN** Azami reports the original failure and the unconfirmed Worker restart
- **AND** it guides the user to `azami node show` and `azami worker restart`

#### Scenario: Start a stopped registration

- **WHEN** restart targets a verified loaded but stopped macOS job
- **THEN** it kickstarts that domain and label without force-killing a process

#### Scenario: Restart after rate exhaustion

- **WHEN** a user explicitly restarts the owned Linux service after its start limit is hit
- **THEN** only that unit's counter is reset before starting
- **AND** automatic retries cannot reset the counter


### Requirement: Preserve concurrent definition changes

Creating an owned definition SHALL use an operation that cannot replace an
existing file. Removal SHALL move the actual file into private recovery
storage and retain it permanently, without deleting after inspection.
The result SHALL report the retained paths, including ownership metadata.
Partial failures SHALL identify the recovery directory.

#### Scenario: A definition appears during provider verification

- **WHEN** another writer creates the plist while install waits for Herdr
- **THEN** installation fails without replacing that file or registering it

#### Scenario: A definition changes while the process stops

- **WHEN** another writer edits the plist during graceful stop
- **THEN** uninstall retains the moved file and reports its recovery path
- **AND** edits through an open descriptor after the move also remain intact

### Requirement: Keep the macOS Worker responsive while the machine is busy

Commands wait for the Worker to verify the calling window. The LaunchAgent
SHALL therefore use the launchd `Interactive` process type, which applies no
resource limits, instead of the throttled default.

#### Scenario: An installed definition predates the process type

- **WHEN** a build that uses the process type manages a definition without it
- **THEN** status and managed start accept the installed definition unchanged
- **AND** the next `azami worker restart` replaces the definition once and starts the same executable and configuration

### Requirement: Bound managed Worker diagnostics independently of build evidence

macOS Worker logs SHALL retain at most a 1 MiB current and a 1 MiB previous
file per stdout/stderr stream without stopping the Worker. Disk writers SHALL
be decoupled from pipe drains by bounded queues; saturation SHALL omit
best-effort diagnostics instead of waiting on the disk writer. Running-build
evidence SHALL be stored separately in a private startup record under 4 KiB
and validated against the current PID and process start time.

#### Scenario: Diagnostic retention removes the startup line

- **WHEN** the running Worker's startup line is absent from retained logs
- **THEN** status still reports its verified running build from the startup record

#### Scenario: The disk writer cannot consume its queue

- **WHEN** a managed diagnostic queue is full
- **THEN** the pipe drain continues consuming and omits excess diagnostic chunks
- **AND** foreground stream behavior and Worker delivery/reconnection behavior remain unchanged

#### Scenario: Logging initialization fails

- **WHEN** a managed Worker fails before its normal log pipes are ready
- **THEN** launchd stderr preserves the failure in a private startup log
- **AND** status reports its path and startup truncates it when larger than 64 KiB

#### Scenario: A Worker exits with queued diagnostics

- **WHEN** a managed Worker exits after a quick failure or graceful shutdown
- **THEN** it closes log pipes and waits up to 500 ms total for final lines
- **AND** a blocked writer or inherited pipe cannot extend that deadline

#### Scenario: Herdr starts more than ten minutes after the Worker

- **WHEN** Herdr is absent for over ten minutes and then appears at the saved socket
- **THEN** the same Worker continues its existing retry loop and observes Herdr
- **AND** no supervisor restart or new Worker process is needed


### Requirement: Manage Linux Worker session startup without changing linger

Linux Worker SHALL expose the four lifecycle commands through systemd user
services. It SHALL preserve common ownership, provider, receipt, retention
and running-build contracts. Diagnostics SHALL use journal from startup,
without macOS log machinery. It SHALL NOT change linger; it SHALL show the
user-run command and report effective startup scope or unknown.

#### Scenario: Foreign systemd configuration

- **WHEN** the loaded unit has a foreign fragment, drop-ins, stale definition or conflicting enable link
- **THEN** the operation fails without replacing it or stopping its process

#### Scenario: Graceful stop cannot finish

- **WHEN** the owned Worker is still active when the 30-second polling window is checked between manager observations
- **THEN** restart/uninstall preserves evidence, reports timeout and starts no replacement
- **AND** each manager command has a separate 35-second timeout, so total elapsed time may exceed 30 seconds
- **AND** neither the CLI nor the verified unit escalates to SIGKILL

#### Scenario: Early failure and retained build evidence

- **WHEN** the Worker fails before normal initialization or journal retention removes its startup line
- **THEN** early diagnostics use journal and status shows its viewing command
- **AND** running-build evidence remains separate and validated against the process instance

#### Scenario: Existing linger or unavailable observation

- **WHEN** status observes enabled, disabled or unavailable linger
- **THEN** it reports the corresponding effective startup scope or unknown
- **AND** install and uninstall do not change account-wide linger

### Requirement: Preserve native tool discovery in managed Workers

Worker install SHALL save the invoking PATH's absolute entries in order and
discard relative/empty entries, without expanding the environment allowlist.
Repeat install SHALL save only the filtered PATH from the invoking terminal for
the next Worker start. It SHALL reject a PATH with no usable absolute entries
before changing ownership data. Existing minimal-PATH manifests SHALL remain
readable.

#### Scenario: Codex depends on another PATH runtime

- **WHEN** codex and its runtime are in separate absolute PATH directories
- **THEN** both are available in the generated service environment
- **AND** the delivery resolver and service diagnostics use that environment

#### Scenario: Repeat install from a different terminal

- **WHEN** only the invoking terminal PATH differs
- **THEN** install atomically saves the new PATH in the owned manifest and preserves all other settings
- **AND** the manager definition and the Worker process are left as found
- **AND** the CLI explains that the PATH takes effect at the next start, or with `azami worker restart` for a running Worker

#### Scenario: PATH save is interrupted

- **WHEN** an install is interrupted before or after publishing the new manifest
- **THEN** the next install can verify the same manager definition against either complete manifest
- **AND** it does not have to unload, reload or start the Worker to finish saving PATH

#### Scenario: No usable PATH entries

- **WHEN** the filtered PATH has no usable absolute entries
- **THEN** install refuses the change and guides the caller to retry from a terminal with a usable PATH

#### Scenario: Codex cannot run in the saved environment

- **WHEN** Codex or a required dependency is missing or queue capability fails
- **THEN** install may continue but install/status warn that Codex-window delivery is unavailable
- **AND** JSON includes the detected executable or null, capability status and repair commands
