## MODIFIED Requirements

### Requirement: Publish verified Azami binaries

A GitHub Release for a version tag beginning with `v` SHALL provide Azami
archives for `x86_64-unknown-linux-gnu`, `aarch64-apple-darwin`, and
`x86_64-pc-windows-msvc`, with a matching SHA-256 checksum for each archive.
The archives SHALL share the release tag and its source revision.

#### Scenario: Build the release assets

- **WHEN** a version tag is pushed
- **THEN** the release workflow attaches all three archives and their checksums to the same GitHub Release

### Requirement: Document direct installation from an archive

The README and release guide SHALL direct users to Homebrew for Apple
silicon macOS, WinGet for Windows x64, and mise for Linux x64 glibc. The
release guide SHALL describe how to verify a downloaded release archive
against its SHA-256 checksum before extraction. The release workflow SHALL
omit shell installer assets.

#### Scenario: Install from the documented OS entry

- **WHEN** a user follows the installation instructions for a supported operating system
- **THEN** the package manager selects the platform's archive from the common release
- **AND** the user can invoke `azami` after the package manager’s documented shell setup, including normal mise activation where used

#### Scenario: Install a downloaded binary

- **WHEN** a user needs a downloaded archive for offline use or recovery
- **THEN** the release guide identifies the matching checksum and verifies the archive before extraction
- **AND** the user can run the verified binary from a directory already on their `PATH` without editing shell startup files

### Requirement: Attest public release archives

The release workflow SHALL attest macOS and Linux archives on public tag
builds. The authorized platform-check candidate build SHALL attest the final
Windows ZIP before tagging. The tag workflow SHALL verify and publish the
approved ZIP unchanged. Pull request runs SHALL skip attestation.

#### Scenario: Verify a public release archive

- **WHEN** the user downloads an archive from a versioned public release
- **THEN** the documented GitHub CLI command verifies the repository and signer workflow for that archive
- **AND** verification uses the source tag ref for macOS and Linux, or the commit resolved from the release tag for the Windows candidate build

#### Scenario: Plan a release from a pull request

- **WHEN** a pull request triggers the release workflow
- **THEN** the workflow does not publish artifact attestations

#### Scenario: Publish the pre-tag Windows candidate

- **WHEN** the tag identifies the approved Windows candidate run and final ZIP digest
- **THEN** the tag workflow verifies the run, exact tag commit, intended version, ZIP checksum and candidate build attestation before publication
- **AND** it publishes those same Windows bytes without rebuilding or replacing their build provenance

#### Scenario: Reject a mismatched Windows package

- **WHEN** the selected run, commit, version, ZIP bytes, or candidate provenance is missing or does not match the approved evidence
- **THEN** the release workflow stops before publication

### Requirement: Distribute public release archives through Homebrew

The Homebrew formula SHALL install the matching public Azami GitHub Release
archive over HTTPS and verify its SHA-256 checksum. Retain Apple silicon
macOS and x86-64 Linux formula support in this change. The documentation
SHALL present Homebrew as the macOS entry and mise as the default Linux
entry. Timing of Linuxbrew removal is independent of Windows distribution.

#### Scenario: Publish the formula after a stable release

- **WHEN** the stable Azami tag matches the workspace manifests and lockfile and the public release has published the required Homebrew archives
- **AND** the corresponding SHA-256 files are publicly downloadable and match the published asset digests
- **THEN** the release workflow updates the public tap with the versioned archive URLs and matching checksums using a credential scoped to the tap

#### Scenario: Keep the existing formula when publication is ineligible

- **WHEN** the source repository or tap is private, the release is a draft or prerelease, or a required Homebrew asset or checksum is missing or invalid
- **THEN** the publishing workflow leaves the tap unchanged

#### Scenario: Migrate the provisional source formula

- **WHEN** the existing formula installs from source and its version matches the eligible public release
- **THEN** the workflow replaces it with the archive formula
- **AND** a repeated or older release does not replace an equal or newer archive formula

#### Scenario: Install or upgrade anonymously

- **WHEN** a user installs or upgrades from the public tap on a supported platform
- **THEN** Homebrew verifies the archive with the checksum in the formula
- **AND** the installation needs neither repository credentials nor a Rust toolchain

## ADDED Requirements

### Requirement: Distribute the public Windows ZIP through WinGet

The supported Windows entry SHALL be a user-scope WinGet portable package
that references the published x64 ZIP and its SHA-256 hash. Upgrading the
package SHALL preserve stored enrollment. The final ZIP SHALL
be qualified under the pre-tag exact-SHA evidence contract. WinGet catalog
delay or rejection SHALL NOT gate Homebrew or mise.

#### Scenario: Install and upgrade the portable package

- **WHEN** a standard Windows user installs or upgrades Azami through WinGet
- **THEN** the `azami` command runs the selected release
- **AND** an existing enrollment remains usable after the upgrade

#### Scenario: The WinGet catalog is pending or refuses the manifest

- **WHEN** the stable release assets are public and the WinGet catalog has not accepted the manifest
- **THEN** the Windows package channel remains pending or blocked
- **AND** the verified Homebrew and mise channels proceed under their existing rules

### Requirement: Distribute the public Linux archive through mise

Linux x64 glibc installation SHALL use the public GitHub backend in mise.
The release archive name and contents SHALL allow platform selection and
expose the runnable Azami executable after extraction.

#### Scenario: Install from GitHub through mise

- **WHEN** a user on the supported Linux target selects the Azami GitHub repository in mise
- **THEN** mise selects the Linux archive from the stable release and exposes the `azami` command without a separately maintained registry entry
