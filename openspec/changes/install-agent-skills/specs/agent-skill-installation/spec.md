## Purpose

Distribute concise, role-specific Azami skills safely to supported local agents and keep installed instructions aligned with the executable without activating unrelated workflows.

## ADDED Requirements

### Requirement: Install and display two role skills

Azami SHALL provide skills install, status, uninstall and show. Install SHALL include both azami-coordinator and azami-member for detected supported local providers unless --agent selects one. Show SHALL display the same canonical bundled English bodies offline without installation or identity lookup. Each body SHALL target 350–550 words and at most 90 logical lines.

#### Scenario: Use installed providers by default

- **WHEN** install detects Claude Code, Codex or both through supported local evidence
- **THEN** it previews and installs both roles for each selected provider
- **AND** when no provider is detected it stops with explicit selection guidance

#### Scenario: Read without installation

- **WHEN** a user runs skills show with member, coordinator or no role
- **THEN** it prints the selected bundled body or both bodies with exit zero and no network or state mutation

### Requirement: Avoid implicit activation outside a Run

Both skills SHALL ship explicit-only provider metadata and role-specific descriptions. Bodies SHALL require a verified active seat, distinguish coordination from receipt of work, and stop outside an active Run without seeking Operator credentials. Japanese users SHALL receive responses in their requested language without translating command identifiers.

#### Scenario: Work outside Azami

- **WHEN** a fresh session performs unrelated work without explicit role-skill invocation
- **THEN** neither role body is implicitly loaded and neither starts an Azami workflow

#### Scenario: Choose the matching role

- **WHEN** a seated session selects a role skill for explicit invocation
- **THEN** the description and body distinguish coordinator duties from a recipient's bounded Task
- **AND** an unverified role does not justify acquiring Operator authority

### Requirement: Prevent duplicate and foreign installation

Installation SHALL use independent regular directories only in standard HOME/.agents/skills and HOME/.claude/skills roots. It SHALL reject unsupported layouts and foreign collisions before mutating any selected target, never repair user layouts, and disclose inspection limits.

#### Scenario: Unsupported layout

- **WHEN** preflight finds shared or symlinked roots, linked skill entries/files, custom discovery overrides, legacy duplicates, repository shadowing or uninspectable relevant paths
- **THEN** it stops before changes, names the paths and reason, and suggests separate standard folders or skills show

#### Scenario: Shared skill root

- **WHEN** selected providers' roots resolve to the same directory
- **THEN** install refuses before any mutation and names the conflicting paths, explains the shared layout in plain language, and suggests separate standard folders or skills show

#### Scenario: Same name belongs to another installation

- **WHEN** preflight finds foreign, modified or uninspectable conflicting entries
- **THEN** it reports paths and stops without overwriting or deleting those entries

### Requirement: Track revisions and preserve edits

Status SHALL distinguish bundled and installed versions and content revisions, including develop builds sharing a version. Install SHALL update only unchanged owned regular files. Uninstall SHALL remove only verified owned entries, preserve modified or foreign material, and report partial outcomes honestly.

#### Scenario: Upgrade and update

- **WHEN** a newer bundled revision differs from an unchanged owned installation
- **THEN** status identifies it as outdated and recommends skills install
- **AND** install updates it without requiring a separate update command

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

Updates SHALL record recoverable per-destination staging state and verified hashes. Status SHALL remain read-only; install SHALL reconcile only verified owned state, preserve concurrent edits, and report partial outcomes.

#### Scenario: Stop between directory replacement and manifest update

- **WHEN** installation is interrupted after a destination changes
- **THEN** status explains the incomplete transaction and the next install safely reconciles it or preserves changed material with conflict guidance

### Requirement: Support reading and repeated use

Bodies SHALL work when explicitly read through skills show without provider invocation. Acceptance SHALL distinguish delivery-only, display-only and installed modes, verify a second distinct Task and post-compaction use, and document explicit reinvocation or rereading when context is lost. Passing installed tests SHALL NOT replace delivery-only evidence.

#### Scenario: Continue after compaction

- **WHEN** conversation compaction precedes another Task in an acceptance set
- **THEN** the installed-mode harness explicitly reinvokes the role, or the display-mode agent rereads skills show
- **AND** the agent verifies current identities and scope rather than reusing the previous Task's values
- **AND** delivery-only evidence uses only new delivery guidance without either skill entry point
