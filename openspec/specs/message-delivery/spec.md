# message-delivery Specification

## Purpose

Record why a native Delivery did not send input, and preserve input evidence
when an attempt may already have reached its destination.

Requirements that call for input admission apply to the native route that
uses an admission permit. The [direct window route](../../changes/deliver-directly/specs/direct-delivery/spec.md)
uses its own offer, window check, and outcome rules. Both routes use the
applicable local hook settings requirements below.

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

After admission, the Worker SHALL report definitive non-submission with
the deadline reason if pre-write session observation or Claude socket
preparation exhausts the deadline. The report SHALL identify the
original input admission.

#### Scenario: The deadline expires before the macOS socket can receive input

- **WHEN** socket connection, write readiness, or the final socket observation expires before any input can be sent
- **THEN** the Worker reports the existing deadline non-submission reason for the original admission

#### Scenario: Session reobservation or Linux socket preparation expires

- **WHEN** session reobservation, Linux socket connection, or final Linux socket observation expires before any input can be sent
- **THEN** the Worker reports the existing deadline non-submission reason for the original admission

#### Scenario: An operation fails before the deadline

- **WHEN** connection fails or observation is unavailable before the deadline
- **THEN** the Worker reports unavailability for the original admission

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

### Requirement: Locate a native Delivery deadline before input

The Worker SHALL emit one structured diagnostic for a known native
Delivery deadline before input. It SHALL include the Delivery ID,
attempt start, Bind and Begin start offsets and durations when attempted,
permit time remaining at acknowledgement when available, and the last
stage. It SHALL omit input text, credentials, and pane contents.

#### Scenario: Admission or adapter work exhausts the budget

- **WHEN** native Delivery expires before input during admission, session reobservation, or endpoint preparation
- **THEN** the diagnostic identifies the last stage and includes the available admission timings
- **AND** the Worker keeps the existing Delivery disposition and recovery behavior

#### Scenario: A foreground retry reaches its own limit

- **WHEN** macOS Claude foreground reobservation uses its retry budget while the overall Delivery budget still has time
- **THEN** the Worker retains the selection diagnostic and its reobservation details

#### Scenario: The admission wait ends without a reply

- **WHEN** Bind or Begin reaches a known deadline without a conclusive reply
- **THEN** the deadline diagnostic preserves the unconfirmed admission outcome and advises checking the Delivery before resending
- **AND** an admission retry interrupted by Worker shutdown does not produce a deadline diagnostic

#### Scenario: The deadline expires after Begin acknowledges

- **WHEN** the Worker receives Begin's acknowledgement and the deadline expires before adapter invocation
- **THEN** the deadline diagnostic identifies the stage after acknowledgement

#### Scenario: Delivery sends input or has an uncertain handoff

- **WHEN** the Worker sends input successfully or may already have submitted it
- **THEN** it emits no pre-input deadline diagnostic for the attempt

### Requirement: Codex delivery checks its thread store

The Worker SHALL verify the exact pane thread before admission when it can
pin the queue RPC to the same Codex endpoint. An inconclusive lookup
SHALL preserve the existing binding and admission checks.

#### Scenario: The selected executable cannot see the pane thread

- **WHEN** the pinned Codex endpoint reports that the pane thread is absent
- **THEN** the Worker defers delivery without requesting input admission or issuing the queue RPC
- **AND** the delivery and Member observation show the store diagnostic

#### Scenario: The queue RPC fails after admission

- **WHEN** the Worker's Codex queue RPC fails or its reply is unavailable
- **THEN** the Worker records a fixed diagnostic category
- **AND** it preserves the uncertain outcome without recording the input body or the raw response

#### Scenario: An unadmitted Message notice reaches a missing Codex thread

- **WHEN** the pinned endpoint reports that the pane thread is absent before the notice is bound or admitted
- **THEN** the Worker SHALL use the existing bounded notice retry
- **AND** sender lookups SHALL show the cause during retries and after expiry
- **AND** the first successful admission SHALL permit only one input
