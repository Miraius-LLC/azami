# Spec Delta

## Purpose

Keep local Worker and hook installations aligned with the selected installed executable while preserving user configuration and delivery safety.

## ADDED Requirements

### Requirement: Preserve saved Worker installation intent

Repeated full `azami setup` SHALL use the owned saved configuration, preserving executable entry, configuration path, working directory, Herdr socket, and the rest of the environment. Refreshing PATH follows the service-autostart contract. It SHALL reject conflicting explicit overrides and foreign or edited service definitions without changing them.

#### Scenario: Ambient environment changes
- **WHEN** installation is repeated with no explicit overrides and a different shell PATH or Herdr environment
- **THEN** PATH is refreshed and the saved Herdr socket and other settings remain authoritative

#### Scenario: Explicit configuration conflicts
- **WHEN** installation specifies a value different from the saved configuration or encounters an edited service definition
- **THEN** it reports a configuration conflict without stopping the Worker or overwriting the installation

### Requirement: Preserve process state on first-stage repeat installation

In stage 1, repeating registration for an owned Worker with the same filtered PATH SHALL report its current state without starting or restarting it. A stopped Worker SHALL be reported with guidance to explicit restart. An identical registration SHALL stay unchanged even when Herdr is unavailable.

#### Scenario: Same build and same registration
- **WHEN** installation is repeated for the same build and saved settings
- **THEN** the registration stays unchanged and the current process is left running or stopped as found

#### Scenario: User-stopped Worker with Herdr unavailable
- **WHEN** the user stopped an owned Worker and Herdr is unavailable
- **THEN** repeated install leaves it stopped and reports its state and explicit restart guidance without requiring live Herdr verification

### Requirement: Converge owned hooks to a verified executable entry

In stage 1, `hooks install` SHALL point owned unedited hooks to the currently selected azami executable, using a verified stable executable entry when available. It SHALL preserve unrelated settings and reject user-edited owned entries rather than overwrite them. It SHALL NOT create an unverified global executable alias.

#### Scenario: Homebrew replaces a versioned directory
- **WHEN** the current executable belongs to a Homebrew installation with a verified stable bin entry
- **THEN** installed hooks use that entry rather than a version-specific Cellar path

#### Scenario: Direct installation moves
- **WHEN** the current executable has no verified stable entry and owned unedited hooks reference a previous location
- **THEN** repeated installation replaces those hook entries with the selected absolute executable path
- **AND** a later move requires repeating `hooks install`

#### Scenario: Prior release at its official Homebrew launcher
- **WHEN** a marked hook has the exact generated command and matching route, and its recorded path is the official Homebrew launcher resolving to the verified release keg
- **THEN** install can retarget the hook to the selected executable without running the prior target

#### Scenario: Hook pins a copy or alternate link to a prior release
- **WHEN** the hook names a user-selected copy or alternate link whose executable bytes match a verified prior release
- **THEN** install reports an ownership conflict and preserves both provider settings files

#### Scenario: User modifies a hook
- **WHEN** a previously owned hook entry has been edited by the user
- **THEN** installation reports the conflict and preserves the edited entry and unrelated settings

### Requirement: Verify existing Codex hook routing on repeated installation

In stage 1, `hooks install` SHALL verify an existing routed Codex hook against the socket and Codex home derived from the current installation environment. A routing mismatch SHALL return `hook_settings_conflict` and leave both provider settings files unchanged.

#### Scenario: Unedited hook with a different current runtime directory
- **WHEN** the current installation environment would generate a different socket or Codex home for the existing routed Codex hook
- **THEN** installation reports a conflict and preserves both settings files even if the hook is unedited

#### Scenario: Repeat with the original installation environment
- **WHEN** the original installation environment reproduces the saved socket and Codex home and the hook passes the other ownership checks
- **THEN** the routed hook is eligible for convergence with the same routing arguments

### Requirement: Preserve independent skill installation

Worker and hook installation SHALL NOT implicitly replace skills. `skills install` SHALL retain its existing revision comparison, ownership, conflict, and preservation behavior.

#### Scenario: User-edited skill during convergence
- **WHEN** Worker or hook convergence runs while a bundled skill has local edits
- **THEN** the skill remains untouched
- **AND** an explicit `skills install` retains its existing conflict behavior
### Requirement: Converge the installed executable identity

In stage 2, repeated full `azami setup` SHALL activate a changed executable only at a verified safe point. It SHALL compare startup identity with the selected executable and leave an identical running build untouched. A stopped delivery child SHALL start through convergence only under the same live managed host when verified evidence attributes its stop to an unfinished committed activation and rules out a superseding action. Convergence SHALL NOT start a stopped host.

#### Scenario: Resume a verified interrupted activation
- **WHEN** the installer exits after the live host commits an activation
- **THEN** the host continues one bounded attempt after verifying the old child exited under that transition, and a repeated install observes or joins that attempt
- **AND** it verifies the replacement startup identity and completes the transition

#### Scenario: Deliberate or unexplained stop
- **WHEN** an installed Worker was deliberately stopped or the live host is missing or its stop cannot be attributed to an unfinished committed activation
- **THEN** repeated installation reports it stopped and guides the operator to explicit restart without starting it
- **AND** a stale transition record or an operator stop superseding a committed transition does not authorize recovery

#### Scenario: Same version rebuilt
- **WHEN** the selected executable changes but its package version remains unchanged
- **THEN** installation recognizes the changed executable and requests safe activation

#### Scenario: Identical running build
- **WHEN** the owned Worker runs the selected executable identity
- **THEN** installation succeeds without restarting or rewriting saved settings

#### Scenario: Unknown running identity or unsupported safe activation
- **WHEN** a running Worker cannot supply the identity or safe activation evidence required by the installer
- **THEN** installation leaves it running and reports that automatic activation is unavailable

### Requirement: Activate only between delivery operations

In stage 2, activation SHALL prevent new delivery admission atomically before confirming a safe point and SHALL preserve accepted delivery outcomes and receipt evidence. It SHALL NOT infer non-input from a missing receipt, disconnection, cancellation, or timeout. A stale acknowledgement SHALL NOT authorize stopping a Worker.

#### Scenario: Delivery races with activation
- **WHEN** an offer or input operation races with a safe-point request
- **THEN** it either completes under the old Worker before activation or remains recoverable without input under existing delivery rules
- **AND** activation neither duplicates input nor switches an uncertain native input to Herdr

#### Scenario: Busy Worker exceeds the wait budget
- **WHEN** accepted work cannot reach a safe point within the installation wait budget
- **THEN** installation reports busy, leaves the Worker running, and permits retrying full `azami setup`
- **AND** elapsed time is not evidence that an input was never submitted

#### Scenario: Receipt or caller failure during transition
- **WHEN** a late receipt arrives or the installer disappears during activation
- **THEN** receipt evidence remains accepted or durably recoverable and an uncommitted preparation releases its admission pause
- **AND** retrying installation reconciles any committed transition without starting a second Worker

### Requirement: Keep activation ownership and failure visible

In stage 2, installation SHALL control only its owned user service, verify the replacement startup identity, and report success only after verification. It SHALL NOT force-kill a busy Worker, adopt a foreground or Homebrew-managed service, download binaries, rewrite Homebrew files, or silently roll back installed packages.

#### Scenario: Replacement fails or changes again
- **WHEN** the replacement fails to start or the selected executable changes during activation
- **THEN** installation reports the observed running or stopped state and a safe next action without claiming convergence
- **AND** repeated installation remains possible using the preserved configuration

### Requirement: Preserve receipts from effective hook executables during activation

Stage 2 activation SHALL keep the existing receipt address, listener and
wire format available from before prepare through replacement and startup
failure. The managed host SHALL own the listener independently of the delivery
child. Unsupported host, endpoint, or wire compatibility SHALL cause refusal
before stopping a running Worker.

#### Scenario: Retained previous-release executable during replacement
- **WHEN** a supported transition expressly retains a previous-release hook and that hook fires at the supported address after the old delivery child exits and before the replacement is ready
- **THEN** the unchanged listener accepts the request and acknowledges it after durable retention
- **AND** the replacement submits it for the correct delivery without duplicate input

#### Scenario: Unsupported existing registration or receipt endpoint
- **WHEN** the running Worker owns its listener directly or the transition cannot prove continuity for the hook's address and protocol
- **THEN** install leaves the running Worker in place and reports the blocker without rewriting hook settings

### Requirement: Acknowledge durable hook receipt intake

The host SHALL enforce private, same-user access, bounded intake and the
saved origin and Node scope. It SHALL acknowledge only durable evidence
and preserve saved records until a definitive disposition.

#### Scenario: Intake storage is unavailable
- **WHEN** a receipt cannot be saved because the queue is full or its storage has failed
- **THEN** the host does not acknowledge it as saved, retains previously accepted records and exposes the failure through existing diagnostics

### Requirement: Validate native session before saving a hook receipt

The host SHALL use independent fresh provider observation to require exactly
one matching native session before storage and durable acknowledgement,
including while no delivery child runs. It SHALL retain validated evidence
after that session moves or ends and reject missing or ambiguous matches.

#### Scenario: Hook fires without a delivery child
- **WHEN** a receipt arrives with a uniquely observed matching native session
- **THEN** the host saves and acknowledges it, and the next child forwards it even if that session later moves or ends

#### Scenario: Wrong session or observation unavailable
- **WHEN** the report names a different, ended or ambiguous native session, or provider observation remains unavailable within the validation budget
- **THEN** the host does not save or acknowledge it and reports the validation failure without treating missing evidence as proof of non-input

### Requirement: Fence the retiring generation before activation

Activation SHALL require a generation-scoped server barrier that accounts
for all in-transit offers. Every unsettled unaccepted offer SHALL have a
durable fenced reservation and an available reoffer path. The Worker SHALL
refuse retirement when this proof is unavailable.

#### Scenario: Generation fence Event is unavailable despite capability
- **WHEN** any outstanding unaccepted offer uses an unfenced reservation
- **THEN** install refuses activation before stopping the old child

#### Scenario: Eligible old offer returns only through a new generation
- **WHEN** an unaccepted fenced offer still meets the existing Task, binding and input-state recovery conditions
- **THEN** the server can reoffer the same Delivery only to an eligible later generation
- **AND** obsolete or uncertain offers follow their existing outcome without new input

### Requirement: Verify readiness and handle disconnect around commit

The host SHALL open replacement admission only after verifying target
identity, the same authenticated origin and Node, a new usable generation
and subscription with recovery support, fresh observations, and receipt access.
A pre-commit disconnect SHALL invalidate preparation. A committed transition
without verified barrier and retirement evidence SHALL keep admission
closed and SHALL NOT authorize a replacement launch.

#### Scenario: Connection changes before commit
- **WHEN** the retiring generation disconnects before commit
- **THEN** a new prepare is required on a fresh connection and the old acknowledgement cannot authorize retirement

#### Scenario: Disconnect interrupts committed retirement
- **WHEN** transport or control disconnects after commit
- **THEN** the same host continues only on matching sealed-barrier and controlled-exit evidence
- **AND** an ambiguous transition stays visible with admission closed

#### Scenario: Managed delivery cannot open
- **WHEN** the managed host or its child cannot open delivery admission
- **THEN** `azami node show` reports the last known admission state and guidance for the failed stage
- **AND** status requests can report the waiting stage while Open confirmation is still pending
- **AND** the diagnostic does not expose credentials or peer identities
- **AND** a host or child that predates these diagnostics can continue using the existing control protocol

#### Scenario: Managed delivery is stopping
- **WHEN** the managed Worker begins shutdown and waits for its delivery child to exit
- **THEN** `azami node show` reports that it is stopping with delivery admission closed

### Requirement: Settle receipts only for the active claim

The host SHALL bind a receipt claim to origin, Node, child instance, connection
generation, command ID and attempt token. Only a matching current claim with a
definitive typed submission result SHALL settle the record. Unknown outcomes,
temporarily unavailable ledger support and stale confirmations SHALL retain
the original evidence for retry.

#### Scenario: Server commits but the response is lost
- **WHEN** the original RPC response is lost, the child is replaced and its stale confirmation arrives
- **THEN** the host retains the record and the new child retries the same command ID and payload
- **AND** the ledger contains one Receipt and the provider records one input, counted independently

#### Scenario: Definitive terminal rejection
- **WHEN** a matching submission returns a typed terminal rejection under the existing Worker classification
- **THEN** the host preserves the rejected evidence and reports rejection without claiming server acceptance

### Requirement: Confirm hook installation

Successful `azami hooks install` SHALL identify the Claude Code and Codex
settings files and distinguish updated files from already configured files.
JSON SHALL include each `settings_file` and whether it `changed` in
`result.settings`. Existing warning details remain available.

#### Scenario: Repeat installation

- **WHEN** hook installation is repeated with both settings already configured
- **THEN** the result identifies both settings files as unchanged
