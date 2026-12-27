# release-distribution Specification

## Purpose

Publish verified Azami binary archives and document direct installation.

## Requirements

### Requirement: Publish verified Azami binaries

A GitHub Release for a version tag beginning with `v` SHALL provide Azami
archives for `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`, with
a matching SHA-256 checksum for each archive.

#### Scenario: Build the release assets

- **WHEN** a version tag is pushed
- **THEN** the release workflow builds the two named archives and attaches
  them and their checksums to the GitHub Release

### Requirement: Document direct installation from an archive

The README and release guide SHALL explain how to verify the matching
SHA-256 checksum and install the extracted binary in a directory already
on `PATH`. The release workflow SHALL omit shell installer assets.

#### Scenario: Install a downloaded binary

- **WHEN** a user downloads the archive and its checksum for their platform
- **THEN** the documented procedure verifies the archive before extraction
- **AND** the user can install the binary without editing shell startup files

### Requirement: Attest public release archives

The release workflow SHALL publish GitHub build provenance for both Azami
archives on public release tag builds. Pull request runs SHALL skip attestation.
The release guide SHALL show how to verify the expected repository, release
workflow, and version tag against a downloaded archive.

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
