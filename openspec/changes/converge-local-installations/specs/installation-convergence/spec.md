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

### Requirement: Converge the installed executable identity

Repeated `worker install` SHALL leave an identical running executable untouched, start an owned stopped installation, and activate a changed executable only at a verified safe point. It SHALL compare running startup identity with the selected installed executable, rather than relying only on version strings or the current contents of the old executable path.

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

Activation SHALL prevent new delivery admission atomically before confirming a safe point and SHALL preserve accepted delivery outcomes and receipt evidence. It SHALL NOT infer non-input from a missing receipt, disconnection, cancellation, or timeout. A stale acknowledgement SHALL NOT authorize stopping a Worker.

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

Installation SHALL control only its owned user service, verify the replacement startup identity, and report success only after verification. It SHALL NOT force-kill a busy Worker, adopt a foreground or Homebrew-managed service, download binaries, rewrite Homebrew files, or silently roll back installed packages.

#### Scenario: Replacement fails or changes again
- **WHEN** the replacement fails to start or the selected executable changes during activation
- **THEN** installation reports the observed running or stopped state and a safe next action without claiming convergence
- **AND** repeated installation remains possible using the preserved configuration

### Requirement: Converge owned hooks to a verified executable entry

`hooks install` SHALL point owned unedited hooks to the currently selected azami executable, using a verified stable executable entry when available. It SHALL preserve unrelated settings and reject user-edited owned entries rather than overwrite them. It SHALL NOT create an unverified global executable alias.

#### Scenario: Homebrew replaces a versioned directory
- **WHEN** the current executable belongs to a Homebrew installation with a verified stable bin entry
- **THEN** installed hooks use that entry rather than a version-specific Cellar path

#### Scenario: Direct installation moves
- **WHEN** the current executable has no verified stable entry and owned unedited hooks reference a previous location
- **THEN** repeated installation replaces those hook entries with the selected absolute executable path
- **AND** a later move requires repeating `hooks install`

#### Scenario: User modifies a hook
- **WHEN** a previously owned hook entry has been edited by the user
- **THEN** installation reports the conflict and preserves the edited entry and unrelated settings

### Requirement: Preserve independent skill installation

Worker and hook installation SHALL NOT implicitly replace skills. `skills install` SHALL retain its existing revision comparison, ownership, conflict, and preservation behavior.

#### Scenario: User-edited skill during convergence
- **WHEN** Worker or hook convergence runs while a bundled skill has local edits
- **THEN** the skill remains untouched
- **AND** an explicit `skills install` retains its existing conflict behavior
