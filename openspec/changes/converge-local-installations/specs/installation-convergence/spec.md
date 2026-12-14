# Spec Delta

## Purpose

Keep local Worker and hook installations aligned with the selected installed executable while preserving user configuration and delivery safety.

## ADDED Requirements

### Requirement: Preserve saved Worker installation intent

Repeated `worker install` SHALL use the owned saved configuration, preserving executable entry, configuration path, working directory, Herdr socket, and environment including PATH. It SHALL reject conflicting explicit overrides and foreign or edited service definitions without changing them.

#### Scenario: Ambient environment changes
- **WHEN** installation is repeated with no explicit overrides and a different shell PATH or Herdr environment
- **THEN** the saved settings remain authoritative and unchanged

#### Scenario: Explicit configuration conflicts
- **WHEN** installation specifies a value different from the saved configuration or encounters an edited service definition
- **THEN** it reports a configuration conflict without stopping the Worker or overwriting the installation

### Requirement: Preserve process state on first-stage repeat installation

In stage 1, repeating registration for an owned Worker SHALL report its current state without starting or restarting it. A stopped Worker SHALL be reported with guidance to explicit restart. An identical registration SHALL stay unchanged even when Herdr is unavailable.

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

In stage 2, repeated `worker install` SHALL activate a changed executable only at a verified safe point. It SHALL compare startup identity with the selected executable and leave an identical running build untouched. A stopped owned Worker SHALL start through convergence only when verified evidence attributes its stop to an unfinished committed activation and rules out a superseding stop.

#### Scenario: Resume a verified interrupted activation
- **WHEN** a committed activation stopped the verified old instance and the installer exited before starting a replacement
- **THEN** a repeated install starts the replacement once if the transition still owns the stop and receipt continuity is verified
- **AND** it verifies the replacement startup identity and completes the transition

#### Scenario: Deliberate or unexplained stop
- **WHEN** an installed Worker was deliberately stopped or its stop cannot be attributed to an unfinished committed activation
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
- **THEN** installation reports busy, leaves the Worker running, and permits retrying `worker install`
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

Stage 2 activation SHALL require verified receipt continuity for every hook executable that can run during the transition, including retained previous-release hooks. If any effective hook cannot preserve receipts during a socket gap, or the executable set is unknown, installation SHALL leave the running Worker in place and report the blocker.

#### Scenario: Retained previous-release executable
- **WHEN** a provider can still invoke a v0.0.2 hook executable that returns immediately if the socket is absent
- **THEN** installation refuses any activation with a socket gap unless verified continuity covers that executable throughout the transition

#### Scenario: Supported hook during a socket gap
- **WHEN** a receipt is emitted after the old socket disappears and before the replacement accepts connections in an eligible transition
- **THEN** the evidence is durably retained and reaches the correct delivery through the replacement without duplicate input
