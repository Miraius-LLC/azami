## ADDED Requirements

### Requirement: Remove local delivery receipt hooks

Azami SHALL provide `azami uninstall hooks` to remove its managed Claude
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

Azami SHALL use the same per-settings-file lock for `azami install hooks` and
`azami uninstall hooks`. It SHALL hold the lock from final snapshot comparison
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
