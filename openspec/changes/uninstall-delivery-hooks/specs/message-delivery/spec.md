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
