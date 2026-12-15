# message-delivery Specification

## Purpose

Record why a native Delivery did not send input, and preserve input evidence
when an attempt may already have reached its destination.

## Requirements

### Requirement: Record native route selection failures before input

The Worker SHALL record a deferral when a native route probe reaches its
deadline before input admission. It SHALL use the existing deadline
non-submission reason when the Ledger accepts that Event and the existing
observation-unavailable reason when that Event is gated. Recovery checks
SHALL distinguish temporary foreground changes and inconsistent pane
observations from a verified change of destination.

#### Scenario: Route probe expires before input

- **WHEN** a native route probe expires before the Worker requests input admission
- **THEN** the Delivery records the deferral and its deadline reason through existing Delivery reporting
- **AND** the Worker sends no agent input
- **AND** if an older Ledger reader gates the deadline detail, the Delivery records an observation-unavailable deferral

#### Scenario: A macOS foreground reobservation expires

- **WHEN** a transient foreground mismatch prompts another socket observation and that observation times out
- **THEN** the Delivery records the deadline as the deferral cause and the Worker diagnostic retains the earlier foreground evidence

#### Scenario: Foreground changes while checking recovery

- **WHEN** a read-only recovery check cannot verify the route because the foreground process changed during observation
- **THEN** the Delivery remains eligible for a later check of the original destination
- **AND** a verified change of the target pane, binding, or native session still blocks recovery
- **AND** the check obtains no input admission and submits no input

### Requirement: Distinguish pre-write deadlines after admission

The Worker SHALL report a deadline as definitive non-submission when
macOS socket setup or final observation expires after admission and before
any input could have been sent. The report SHALL identify the original
input admission.

#### Scenario: The deadline expires before the macOS socket can receive input

- **WHEN** socket connection, write readiness, or the final socket observation expires before any input can be sent
- **THEN** the Worker reports the existing deadline non-submission reason for the original admission

#### Scenario: The deadline expires after partial socket input

- **WHEN** the deadline expires after the Worker may have sent some input
- **THEN** the Worker leaves the outcome uncertain and reconciles the original attempt without sending again

### Requirement: Remove local delivery receipt hooks

Azami SHALL provide `azami hooks uninstall` to remove its managed Claude
Code and Codex delivery receipt hooks. The command SHALL preserve every
unrelated setting value and SHALL succeed without writing when no managed
hook is installed. It SHALL prune hook containers emptied by the removal.
Each changed file SHALL be updated atomically.

#### Scenario: Round trip on an existing provider configuration

- **WHEN** an operator installs and removes the Azami delivery receipt hooks without intervening changes
- **THEN** both provider settings files contain the original JSON settings, with any hook containers emptied by removal pruned

#### Scenario: Preserve unrelated hooks and later edits

- **WHEN** a provider configuration also contains user settings or other hooks
- **THEN** removal preserves those settings and hooks

#### Scenario: Remove a hook that is absent

- **WHEN** neither provider has an installed Azami delivery receipt hook
- **THEN** removal succeeds without creating or rewriting settings files

#### Scenario: Reject malformed settings before writing

- **WHEN** a provider's JSON is invalid or a candidate hook's ownership is ambiguous
- **THEN** Azami reports the failure before changing either settings file

### Requirement: Serialize local delivery receipt hook writes

Azami SHALL use the same per-settings-file lock for `azami hooks install` and
`azami hooks uninstall`. It SHALL hold the lock from final snapshot comparison
through atomic replacement. If Azami cannot acquire the lock because another
writer holds it, or finds that the settings changed since it read them, it SHALL
preserve that file and report `hook_settings_conflict`. If a preceding provider
file was already updated, the diagnostic SHALL report that partial result.

#### Scenario: Preserve settings when another hook command is updating them

- **WHEN** another Azami hook command holds the lock for settings that would be changed
- **THEN** the competing command returns `hook_settings_conflict` without replacing those settings
- **AND** the diagnostic gives the original command as the next action after the competing command finishes

#### Scenario: Preserve a newer settings snapshot

- **WHEN** the final comparison finds settings different from the snapshot used to compute the update
- **THEN** Azami returns `hook_settings_conflict` and preserves the newer settings
