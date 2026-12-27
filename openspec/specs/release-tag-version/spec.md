# release-tag-version Specification

## Purpose

Keep release tags consistent with the committed Cargo version files so that
the published tag identifies the version users install.

## Requirements

### Requirement: Match release tags to committed versions

The pre-push hook SHALL check each destination release tag of the form
`vMAJOR.MINOR.PATCH` or `vMAJOR.MINOR.PATCH-rc.N` (positive N, no leading zeros) against the workspace version in `Cargo.toml` and the
workspace package versions in `Cargo.lock` at the commit identified by the
object being pushed. The check SHALL use version equality.

#### Scenario: The release version is lower than an earlier version

- **WHEN** an annotated `v0.0.1` tag points to a commit whose version files agree on `0.0.1` and an earlier commit declared `0.1.0`
- **THEN** the version check succeeds, even if the checkout is at a different commit

#### Scenario: A release tag is pushed under a different name

- **WHEN** an object for version `0.0.1` is pushed to the destination tag `v0.0.2`
- **THEN** the hook rejects the push with an English diagnostic naming the destination tag and the conflicting Cargo version

#### Scenario: The workspace lockfile disagrees with the tag

- **WHEN** the destination tag matches `Cargo.toml` and a workspace package in `Cargo.lock` has a different version
- **THEN** the hook rejects the push and identifies the package and its locked version in English

#### Scenario: Candidate version mismatch

- **WHEN** a numbered RC destination tag differs from its committed workspace or lock version
- **THEN** the pre-push check rejects it with the conflicting file or package named

### Requirement: Route version checks and workspace checks by ref

The pre-push hook SHALL run the shared workspace check once when the push
includes a branch update, after all release tag checks succeed, unless
the push qualifies for the existing record-only skip. Only a single
qualifying integration-branch update is eligible for that skip.

#### Scenario: Only a matching release tag is pushed

- **WHEN** a push contains a matching release tag and no branch update
- **THEN** the version check succeeds without invoking the shared workspace check

#### Scenario: Only a branch is updated

- **WHEN** a push updates a branch, contains no release tag, and does not qualify for the record-only skip
- **THEN** the existing shared workspace check runs once

#### Scenario: A record-only integration branch update is pushed

- **WHEN** a push contains only an integration-branch update that qualifies for the record-only skip
- **THEN** the hook skips the shared workspace check

#### Scenario: Branch updates accompany a matching release tag

- **WHEN** a push updates one or more branches and also includes a matching release tag
- **THEN** the version check runs for the tag and the shared workspace check runs once

### Requirement: Validate publication before release creation

The release workflow SHALL require validation before any release-creation step. Publishing SHALL reject development versions, unsupported tags, tag/workspace disagreement, missing or mismatched workspace lock entries, and unreadable version data. Every publishing path SHALL depend on successful validation. Publishing SHALL accept stable tags and supported numbered candidate tags only when all workspace versions match the tag.

#### Scenario: Development tag matches manifests
- **WHEN** a publishing run selects v0.0.3-dev with matching development manifests
- **THEN** validation fails before dist host creation or GitHub Release creation

#### Scenario: Stable tag points at development workspace
- **WHEN** v0.0.3 selects a workspace at 0.0.3-dev
- **THEN** validation fails before release creation

#### Scenario: Stable versions disagree
- **WHEN** a stable tag differs from the workspace version or any workspace lock entry is missing or differs
- **THEN** validation fails and no release-creation step runs

#### Scenario: Validation cannot read inputs
- **WHEN** required version files cannot be read or parsed
- **THEN** publication stops rather than skipping validation

#### Scenario: Numbered candidate tag
- **WHEN** a supported numbered candidate tag exactly matches the workspace and all workspace lock entries
- **THEN** validation permits the candidate workflow to continue with prerelease classification
- **AND** it rejects a different candidate number or a mismatched workspace lock entry before publication

#### Scenario: Nonpublishing development plan
- **WHEN** a pull request plans artifacts from a development checkout without publishing
- **THEN** local planning remains possible without granting permission to create a Release

#### Scenario: Stable publication
- **WHEN** a stable tag exactly matches the workspace and all workspace lock entries
- **THEN** validation permits the existing publishing workflow to continue

#### Scenario: Stable selection remains stable

- **WHEN** RC tags exist alongside stable tags
- **THEN** Homebrew comparison and plugin stable-baseline selection exclude the RCs
