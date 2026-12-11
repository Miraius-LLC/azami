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

### Requirement: Keep private Homebrew releases on source builds

The Homebrew tap SHALL continue to use its source formula while the
release assets require repository access.

#### Scenario: Release from a private repository

- **WHEN** a version tag is pushed while the repository is private
- **THEN** the existing Homebrew workflow can update the source formula
  independently of the GitHub Release asset build

### Requirement: Document direct installation from an archive

The README and release guide SHALL explain how to verify the matching
SHA-256 checksum and install the extracted binary in a directory already
on `PATH`. The release workflow SHALL omit shell installer assets.

#### Scenario: Install a downloaded binary

- **WHEN** a user downloads the archive and its checksum for their platform
- **THEN** the documented procedure verifies the archive before extraction
- **AND** the user can install the binary without editing shell startup files
