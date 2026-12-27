## Purpose

Distribute concise, role-specific Azami skills safely to supported local agents and keep installed instructions aligned with the executable without activating unrelated workflows.

## ADDED Requirements

### Requirement: Install and display two role skills

Azami SHALL provide skills install, show, read and uninstall. Install SHALL
include both azami-coordinator and azami-member for detected supported local
providers unless --agent selects one. Each installed role file SHALL instruct the
agent to run skills read for that role. Read SHALL display the current
executable's canonical English bodies offline. The entry point and body
together SHALL target 350–550 instruction words and at most 90 logical lines.

#### Scenario: Use installed providers by default

- **WHEN** install detects Claude Code, Codex or both through supported local evidence
- **THEN** it previews and installs both roles for each selected provider
- **AND** when no provider is detected it stops with explicit selection guidance

#### Scenario: Read without installation

- **WHEN** a user runs skills read with member, coordinator or no role
- **THEN** it prints the selected bundled body or both bodies with exit zero and no network or state mutation

### Requirement: Avoid implicit activation outside a Run

Both skills SHALL ship explicit-only metadata and require a verified seat for seated work. The coordinator skill SHALL guide explicitly delegated Team creation using Azami's configured Operator credential. Agents SHALL neither look for, request, display nor transfer credentials. Responses SHALL preserve the user's language and command identifiers.

#### Scenario: Work outside Azami

- **WHEN** a fresh session performs unrelated work without explicit role-skill invocation
- **THEN** neither role body is implicitly loaded and neither starts an Azami workflow

#### Scenario: Choose the matching role

- **WHEN** a seated session selects a role skill for explicit invocation
- **THEN** the description and body distinguish coordinator duties from a recipient's bounded Task
- **AND** an unverified role does not justify acquiring Operator authority

#### Scenario: Start a Team as explicitly requested

- **WHEN** the user authorizes the coordinator to start a named Team with Operator authority
- **THEN** the skill directs the coordinator to run `team create NAME --operator` with the Formation file and initial seats, letting Azami resolve its configured credential
- **AND** if that credential is unavailable, the skill directs the coordinator to prepare the complete command and ask the Operator once to run it from their configured terminal

### Requirement: Prevent duplicate and foreign installation

Installation SHALL use independent regular directories only in standard .agents/skills and .claude/skills roots under the current user’s home directory. It SHALL reject unsupported layouts and foreign collisions before mutating any selected target, never repair user layouts, and disclose inspection limits.

#### Scenario: Unsupported layout

- **WHEN** preflight finds shared or symlinked roots, linked skill entries/files, custom discovery overrides, legacy duplicates, repository shadowing or uninspectable relevant paths
- **THEN** it stops before changes, names the paths and reason, and suggests separate standard folders or skills read

#### Scenario: Shared skill root

- **WHEN** selected providers' roots resolve to the same directory
- **THEN** install refuses before any mutation and names the conflicting paths, explains the shared layout in plain language, and suggests separate standard folders or skills read

#### Scenario: Same name belongs to another installation

- **WHEN** preflight finds foreign, modified or uninspectable conflicting entries
- **THEN** it reports paths and stops without overwriting or deleting those entries

### Requirement: Track revisions and preserve edits

Status SHALL distinguish bundled and installed versions and content revisions, including develop builds sharing a version. Install SHALL update only unchanged owned regular files. Uninstall SHALL rename verified owned directories into timestamped retained backups outside skill discovery. Modified or foreign installed material SHALL be refused without changes.

#### Scenario: Upgrade and update

- **WHEN** a newer bundled revision differs from an unchanged owned installation
- **THEN** status identifies it as outdated and recommends skills install
- **AND** install updates it without requiring a separate update command

#### Scenario: Replace a full role file once

- **WHEN** install finds an unchanged owned full role file
- **THEN** it replaces that file with the role entry point
- **AND** replacing the executable afterward changes the guidance it can read without modifying the installed entry point

#### Scenario: Preserve local changes

- **WHEN** a file is edited, an unknown file is added or a destination is replaced with a link
- **THEN** update and uninstall preserve that material and explain the conflict

### Requirement: Verify the bounded coordination workflow

Representative fresh Codex and Claude Code sessions SHALL verify role selection and explicit invocation, bounded Task creation, scope-first work, timely blocked progress, unavailable-report escalation, actual evidence and review before closure. The tests SHALL reuse the guide-seated-agents lightweight sets and include an unseated negative case.

#### Scenario: Complete and review a Task

- **WHEN** a coordinator and recipient use their explicitly activated role skills in a fresh representative set
- **THEN** the coordinator gives a small scoped Task and monitors progress
- **AND** the recipient stays within scope and submits actual evidence through stdin
- **AND** the coordinator checks acceptance and evidence before closing

### Requirement: Parse invocation metadata before distribution

Both role frontmatters SHALL parse as YAML mappings with string names/descriptions and boolean disable-model-invocation true. Both Codex policy files SHALL parse with boolean allow_implicit_invocation false. Invalid metadata SHALL fail validation rather than silently discard activation controls.

#### Scenario: Description contains a colon

- **WHEN** either role description contains a colon followed by whitespace
- **THEN** its quoted or block scalar remains a string and invocation controls retain their typed values

### Requirement: Preserve edits during interrupted installation

Updates SHALL stage new files separately and rename old directories into unique timestamped backups outside discovery roots. Ownership metadata SHALL travel with the new directory. An operation containing staged replacement files SHALL be retained and reported. After interruption, install SHALL start fresh or refuse a conflicting destination with guidance.

#### Scenario: Stop between old and new directory renames

- **WHEN** an update stops after retaining the old directory but before publishing the new directory
- **THEN** the next install preserves both retained directories, reports their locations and installs from a fresh staging directory

#### Scenario: Edit after ownership verification

- **WHEN** final verification finds changes in the old directory after it was renamed
- **THEN** Azami keeps the directory and reports its location

### Requirement: Discard completed stock backups

Install SHALL move a completed stock backup to a private operation directory before deleting anything, and reverify its ownership manifest and all files there. Install SHALL restore a backup that fails reverification, or report its retained location if the original path is occupied. This protects edits at the original path through the move. Concurrent writes through file handles opened before the move are outside this guarantee.

#### Scenario: Replace or remove a completed stock backup

- **WHEN** install succeeds and a completed backup contains only previous with an ownership manifest and both files matching a bundled revision
- **THEN** install removes that backup, including the previous directory staged by a successful update
- **AND** edited, foreign, unrecognized and interrupted backups remain available

### Requirement: Support reading and repeated use

Bodies SHALL work when explicitly read through skills read without provider invocation. Acceptance SHALL distinguish delivery-only, display-only and installed modes, verify a second distinct Task and post-compaction use, and document explicit reinvocation or rereading when context is lost. Passing installed tests SHALL NOT replace delivery-only evidence.

#### Scenario: Continue after compaction

- **WHEN** conversation compaction precedes another Task in an acceptance set
- **THEN** the installed-mode harness explicitly reinvokes the role, or the display-mode agent rereads skills read
- **AND** the agent verifies current identities and scope rather than reusing the previous Task's values
- **AND** delivery-only evidence uses only new delivery guidance without either skill entry point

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
