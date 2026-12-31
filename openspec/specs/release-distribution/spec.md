# release-distribution Specification

## Purpose

Publish verified Azami binary archives and document direct installation.

## Requirements

### Requirement: Publish verified Azami binaries

A GitHub Release for a version tag beginning with `v` SHALL provide Azami
archives for `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, and
`x86_64-pc-windows-msvc`, with a matching SHA-256 checksum for each archive.

#### Scenario: Build the release assets

- **WHEN** a version tag is pushed
- **THEN** the release workflow builds the Linux and macOS archives, verifies the approved Windows candidate ZIP for that commit and tag, and attaches all three archives and their checksums to the GitHub Release

### Requirement: Document direct installation from an archive

The README and release guide SHALL explain how to verify the matching
SHA-256 checksum and install the extracted binary in a directory already
on `PATH`. The release workflow SHALL omit shell installer assets.

#### Scenario: Install a downloaded binary

- **WHEN** a user downloads the archive and its checksum for their platform
- **THEN** the documented procedure verifies the archive before extraction
- **AND** the user can install the binary without editing shell startup files

### Requirement: Attest public release archives

The release workflow SHALL publish GitHub build provenance for the Linux and
macOS Azami archives on public release tag builds, and SHALL verify the
platform-check build provenance of the Windows ZIP before publishing. Pull
request runs SHALL skip attestation. The release guide SHALL show how to
verify the expected repository, signer workflow, and version tag or source
commit against a downloaded archive.

#### Scenario: Verify a public release archive

- **WHEN** the user downloads an archive from a versioned public release
- **THEN** the documented GitHub CLI command verifies its build provenance
  against the expected repository, workflow, and version tag

#### Scenario: Plan a release from a pull request

- **WHEN** a pull request triggers the release workflow
- **THEN** the workflow does not publish artifact attestations

### Requirement: Distribute public release archives through Homebrew

The Homebrew formula SHALL install the matching public Azami GitHub Release
archive over HTTPS and SHALL verify its SHA-256 checksum. Supported targets
are Apple silicon macOS and x86-64 Linux.

#### Scenario: Publish the formula after a stable release

- **WHEN** the stable Azami tag matches the workspace manifests and lockfile
  and the public release has published both platform archives
- **AND** the corresponding SHA-256 files are publicly downloadable and match
  the published asset digests
- **THEN** the release workflow updates the public tap with the versioned
  archive URLs and matching checksums using a credential scoped to the tap

#### Scenario: Keep the existing formula when publication is ineligible

- **WHEN** the source repository or tap is private, the release is a draft
  or prerelease, or an expected asset or checksum is missing or invalid
- **THEN** the publishing workflow leaves the tap unchanged

#### Scenario: Migrate the provisional source formula

- **WHEN** the existing formula installs from source and its version matches
  the eligible public release
- **THEN** the workflow replaces it with the archive formula
- **AND** a repeated or older release does not replace an equal or newer
  archive formula

#### Scenario: Install or upgrade anonymously

- **WHEN** a user installs or upgrades from the public tap on a supported
  platform
- **THEN** Homebrew selects the archive for that platform and verifies it
  using the checksum in the formula
- **AND** the installation needs neither access credentials for the repository
  nor a Rust toolchain

### Requirement: Keep development versions distinct

Development manifests and workspace lockfile entries SHALL use the upcoming version with `-dev`; stable releases SHALL omit the suffix. The release guide SHALL require the next development version immediately after stable publication and before subsequent development work.

#### Scenario: Complete version 0.0.3
- **WHEN** version 0.0.3 has been published
- **THEN** a follow-up develop commit changes workspace versions to 0.0.4-dev without moving the published tag

### Requirement: Isolate numbered release candidates

Numbered RCs SHALL use MAJOR.MINOR.PATCH-rc.N with positive N and no leading zeros. They SHALL be immutable GitHub prereleases, never latest. Stable Homebrew and default installation channels SHALL remain unchanged. RC installation SHALL require an explicit version; no shell installer or RC tap SHALL be added.

#### Scenario: Publish an opted-in candidate

- **WHEN** an approved numbered RC is published
- **THEN** all three supported platform archives, checksums, and provenance identify that exact candidate
- **AND** GitHub marks it prerelease and not latest, the stable tap is unchanged, and no shell installer is produced
- **AND** image workflows do not build or publish the RC; local builds remain possible

### Requirement: Promote only verified candidates

Stable promotion SHALL require a maintainer’s record of routine use and its outcomes on both the tested `develop` revision and the exact numbered RC, review and required verification, channel isolation and explicit stable approval. Stable artifacts SHALL be rebuilt with the stable version rather than relabeling candidate artifacts.

#### Scenario: Candidate has missing evidence

- **WHEN** required compatibility, platform, routine-use or channel-isolation evidence is missing or a release-blocking defect remains
- **THEN** promotion stops and the candidate record identifies the missing or failed checks

#### Scenario: Accept a candidate

- **WHEN** acceptance passes and stable publication is approved
- **THEN** the stable commit's difference from the accepted RC is reviewed and stable artifacts receive new smoke verification
- **AND** functional changes require another candidate rather than bypassing candidate acceptance

### Requirement: State candidate rollback limits

Every candidate SHALL document its Ledger and configuration cutover and rollback policy. A return to v0.0.2 SHALL use a separate Ledger and matching deployment. When restoration is required, instructions SHALL verify the backup and disclose the cutoff.

#### Scenario: Prepare a v0.0.3 candidate or final release

- **WHEN** preparing an initial v0.0.3 candidate under [ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md)
- **THEN** the instructions require a fresh Ledger and matching builds
- **AND** any RC-to-final reuse requires reader evidence for the exact final candidate

#### Scenario: Return from a candidate to v0.0.2

- **WHEN** the Operator returns from a v0.0.3 candidate to v0.0.2
- **THEN** instructions preserve candidate data separately and start the old server only with the preserved v0.0.2 Ledger or its verified restore
- **AND** they restore matching configuration and toolchain, resolve uncertain writes before switching, and warn that restoration does not merge new records or undo external work

### Requirement: Recover partial publication without replacing public artifacts

Recovery SHALL inspect existing tags, release metadata, asset digests and image references before retrying. Published candidate identities and bytes SHALL remain immutable. Changed or corrupt candidates SHALL be superseded by another numbered RC; recovery SHALL report partial channel outcomes accurately.

#### Scenario: Publication response is lost

- **WHEN** upload or registry push has an uncertain outcome
- **THEN** recovery checks the exact public identity and provenance before resuming only verified missing steps
- **AND** it does not overwrite conflicting artifacts, move the tag or repeat an unapproved image publication

### Requirement: Verify the committed candidate before tagging

Candidate publication SHALL require successful platform and compatibility workflow evidence for the exact committed release preparation before a release tag is created. Workflow head SHA and actual checkout revisions SHALL match the intended release commit.

#### Scenario: Checks tested another revision

- **WHEN** a workflow tests origin/develop, a moved branch or a called-job revision different from the release commit
- **THEN** tag creation remains blocked until successful matching evidence is available

### Requirement: Exclude candidates from image workflows

RC tags SHALL NOT run image validation or publication jobs. Stable image behavior
SHALL remain unchanged. RC users MAY build locally from the exact commit; no
published RC image SHALL be advertised.

#### Scenario: Candidate selects an image workflow

- **WHEN** an RC tag is pushed or selected through dispatch or a reusable call
- **THEN** image validation and publication jobs are skipped before build or push
