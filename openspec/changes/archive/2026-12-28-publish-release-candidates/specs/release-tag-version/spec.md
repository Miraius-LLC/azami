## MODIFIED Requirements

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

## ADDED Requirements

### Requirement: Guard candidate publication before side effects

Publication SHALL validate stable or numbered RC tags against committed workspace and lock versions before creating releases or uploading public artifacts. Dev, unsupported suffixes and malformed or missing version data SHALL remain rejected. RC acceptance SHALL NOT widen stable-only package comparisons or plugin baseline selection.

#### Scenario: Matching RC passes the mandatory guard

- **WHEN** a numbered RC tag and all committed versions match
- **THEN** the mandatory pre-publication guard permits candidate planning and requires prerelease classification before publication

#### Scenario: Development build is not a candidate

- **WHEN** a dev tag or dev workspace is submitted, even with otherwise matching inputs
- **THEN** publication fails before release creation or public writes

#### Scenario: Stable selection remains stable

- **WHEN** RC tags exist alongside stable tags
- **THEN** Homebrew comparison and plugin stable-baseline selection exclude the RCs
