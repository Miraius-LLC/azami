# release-tag-version Specification

## Purpose

Keep release tags consistent with the committed Cargo version files so that
the published tag identifies the version users install.

## Requirements

### Requirement: Match release tags to committed versions

The pre-push hook SHALL check each destination release tag of the form
`vMAJOR.MINOR.PATCH` against the workspace version in `Cargo.toml` and the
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
