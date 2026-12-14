## ADDED Requirements

### Requirement: Respect personal Codex skill enablement

Azami SHALL read standard personal Codex per-skill enablement rules without
writing provider configuration. It SHALL apply the last matching path or
name rule to each standard personal Codex role skill.

#### Scenario: An unrelated skill is disabled

- **WHEN** a valid rule selects a different skill
- **THEN** status and installation continue using the standard layout

#### Scenario: A targeted Azami skill is disabled

- **WHEN** a user selects an installation that includes a disabled Codex role skill
- **THEN** Azami refuses the install with guidance before writing any selected skill
- **AND** status identifies the affected Codex role separately from its file state
- **AND** Codex configuration and existing skill files are preserved

#### Scenario: Manage another provider or remove an owned skill

- **WHEN** a Codex role is disabled and a user installs only for Claude or uninstalls verified owned skills
- **THEN** Azami applies the existing ownership and layout checks and completes without editing the Codex setting
