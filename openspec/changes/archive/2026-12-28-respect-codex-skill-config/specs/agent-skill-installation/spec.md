## ADDED Requirements

### Requirement: Respect personal Codex skill enablement

Azami SHALL read standard personal Codex per-skill enablement rules without
writing provider configuration. It SHALL apply the last matching path or
name rule to each standard personal Codex role skill.

Azami SHALL read rules from the active Codex home and resolve relative
selectors against that directory. Other keys in the skills table do
not affect Azami's skill operations.

#### Scenario: An unrelated skill is disabled

- **WHEN** a valid rule selects a different skill
- **THEN** status and installation continue using the standard layout

#### Scenario: The Codex skills configuration has an invalid shape

- **WHEN** the skills section or its rule array cannot be decoded, or a decoded rule has both selectors or no usable selector
- **THEN** Azami warns and ignores the malformed section or rule as appropriate and continues with the usable settings

#### Scenario: An explicit Codex install includes a disabled Azami skill

- **WHEN** a user explicitly selects Codex and an Azami role skill is disabled
- **THEN** Azami refuses the install with guidance before writing any selected skill
- **AND** status identifies the affected Codex role separately from its file state
- **AND** Codex configuration and existing skill files are preserved

#### Scenario: Automatic installation includes disabled Codex roles

- **WHEN** the user installs without selecting a provider and one or both Codex roles are disabled
- **THEN** Azami skips each disabled Codex role and warns with the effective rule's file and line
- **AND** a legacy Codex copy of a skipped role does not block installation of other roles
- **AND** Azami installs or updates the other selected roles and exits successfully if those operations succeed or there is nothing eligible to install

#### Scenario: The Codex config is linked to a dotfiles file

- **WHEN** the active Codex config is a symbolic link to a regular file
- **THEN** Azami reads its rules and preserves both the link and its target

#### Scenario: Manage another provider or remove an owned skill

- **WHEN** a Codex role is disabled and a user installs only for Claude or uninstalls verified owned skills
- **THEN** Azami applies the existing ownership and layout checks and completes without editing the Codex setting

### Requirement: Retain only skill workspaces with material

An unchanged current installation SHALL create no per-skill backup or staging
entry. A skill operation SHALL remove its own empty workspace on completion and
preserve workspaces containing retained files or interrupted staging.

#### Scenario: Daily installation finds the same bundled revisions

- **WHEN** a fresh install is followed by repeated installs of the same revisions
- **THEN** the installs leave no per-skill backup entries and status reports none

#### Scenario: An older install left an empty backup directory

- **WHEN** status finds a matching empty directory alongside a real backup
- **THEN** it reports the real backup and leaves both existing directories untouched
