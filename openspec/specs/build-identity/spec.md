# build-identity Specification

## Purpose

Identify development and candidate binaries and running processes without confusing product identity with protocol or Ledger compatibility.

## Requirements

### Requirement: Identify prerelease binaries

Prerelease `azami --version` SHALL report the package version, source commit, and clean, dirty, or unknown source state without contacting a server or loading operational configuration. Stable output SHALL remain `azami MAJOR.MINOR.PATCH` followed by a newline.

#### Scenario: Local edits
- **WHEN** a prerelease is built from a checkout with tracked or nonignored untracked build-input changes
- **THEN** its version output identifies the build commit and dirty state even after the checkout changes again

#### Scenario: Stable installation
- **WHEN** a stable binary reports its version
- **THEN** the output has no appended commit or dirty marker

### Requirement: Build without repository metadata

Builds SHALL succeed without Git or a Git repository. Explicit validated build metadata SHALL support release automation; absent metadata SHALL be shown as unknown rather than clean. Partial or unverifiable metadata SHALL NOT imply clean state.

#### Scenario: Git-free source build
- **WHEN** a source archive is built without supplied metadata or Git
- **THEN** the prerelease binary reports unknown commit and source state

#### Scenario: Only one explicit value
- **WHEN** only a valid commit override is supplied
- **THEN** the build succeeds with that commit and unknown source state
- **AND** a state-only override produces unknown commit and unknown source state

### Requirement: Refresh identity without unnecessary rebuilds

Cargo SHALL watch concrete Git and build-input paths, including linked worktrees, without a separate build entry point. Unchanged inputs SHALL remain fresh. Dirty state SHALL cover build inputs, including untracked inputs, and exclude documentation-only changes. Input changes MAY recompile even if the tuple is unchanged. Unverifiable state SHALL be unknown.

#### Scenario: Commit or cleanliness changes
- **WHEN** HEAD alone changes or source state changes between clean and dirty
- **THEN** the next build embeds the changed tuple
- **AND** another build of the same tuple leaves generated metadata unchanged

#### Scenario: Dirty source edits
- **WHEN** source changes while commit and dirty state remain the same
- **THEN** ordinary source compilation still occurs where needed without rewriting unchanged metadata

#### Scenario: Shared target across checkouts
- **WHEN** two source checkouts build into one target in A, B, A order
- **THEN** each executable identifies the checkout that produced that build
- **AND** another unchanged build remains fresh

#### Scenario: Index-only state change
- **WHEN** only the index changes a build input's staged state
- **THEN** the next build updates clean or dirty without requiring a source edit

#### Scenario: Linked Git metadata removed
- **WHEN** only a linked worktree's `.git` file is removed
- **THEN** the next build reports unknown commit and source state
- **AND** another unchanged Git-free build remains fresh

### Requirement: Identify running processes through retained logs

Server and Worker startup SHALL log package version, commit, source state, role, PID, and UTC startup time from the running binary. Documentation SHALL explain reading that process's retained startup record without restart and SHALL distinguish it from invoking a newly installed binary. No new protocol or Ledger fields SHALL be required.

#### Scenario: Installed executable changes
- **WHEN** an operator inspects retained logs for a still-running process after replacing the executable on disk
- **THEN** the startup record identifies the original process build

#### Scenario: Startup record unavailable
- **WHEN** an older binary or log retention provides no build identity record
- **THEN** the running build is treated as unknown and does not claim local version output proves it
