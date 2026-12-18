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
- **AND** the user can invoke `azami` without editing shell startup files

#### Scenario: Install a downloaded binary

- **WHEN** a user needs a downloaded archive for offline use or recovery
- **THEN** the release guide identifies the matching checksum and verifies the archive before extraction
- **AND** the user can run the verified binary from a directory already on their `PATH` without editing shell startup files

### Requirement: Attest public release archives

The release workflow SHALL publish GitHub build provenance for all Azami
archives on public release tag builds. Pull request runs SHALL skip attestation.
The release guide SHALL show how to verify the expected repository, release
workflow, and version tag against a downloaded archive.

#### Scenario: Verify a public release archive

- **WHEN** the user downloads an archive from a versioned public release
- **THEN** the documented GitHub CLI command verifies its build provenance against the expected repository, workflow, and version tag

#### Scenario: Plan a release from a pull request

- **WHEN** a pull request triggers the release workflow
- **THEN** the workflow does not publish artifact attestations

### Requirement: Distribute public release archives through Homebrew

The Homebrew formula SHALL install the Apple silicon macOS public Azami
GitHub Release archive over HTTPS and verify its SHA-256 checksum. The
release documentation SHALL provide a transition to mise for Linux users
of the earlier formula.

#### Scenario: Publish the formula after a stable release

- **WHEN** the stable Azami tag matches the workspace manifests and lockfile and the public release has published the required artifacts
- **AND** the macOS SHA-256 file is publicly downloadable and matches the published asset digest
- **THEN** the release workflow updates the public tap with the versioned macOS archive URL and matching checksum using a credential scoped to the tap

#### Scenario: Keep the existing formula when publication is ineligible

- **WHEN** the source repository or tap is private, the release is a draft or prerelease, or an expected asset or checksum is missing or invalid
- **THEN** the publishing workflow leaves the tap unchanged

#### Scenario: Migrate the provisional source formula

- **WHEN** the existing formula installs from source and its version matches the eligible public release
- **THEN** the workflow replaces it with the archive formula
- **AND** a repeated or older release does not replace an equal or newer archive formula

#### Scenario: Install or upgrade anonymously

- **WHEN** a user installs or upgrades from the public tap on Apple silicon macOS
- **THEN** Homebrew verifies the archive with the checksum in the formula
- **AND** the installation needs neither repository credentials nor a Rust toolchain

## ADDED Requirements

### Requirement: Distribute the public Windows ZIP through WinGet

The supported Windows entry SHALL be a user-scope WinGet portable package
that references the published x64 ZIP and its SHA-256 hash. Upgrading the
package SHALL preserve stored enrollment and, once automatic input is
available, keep the installed Receipt hook operational.

#### Scenario: Install and upgrade the portable package

- **WHEN** a standard Windows user installs or upgrades Azami through WinGet
- **THEN** the `azami` command runs the selected release
- **AND** an existing enrollment remains usable and any installed Windows Receipt hook can invoke Azami after the upgrade

### Requirement: Distribute the public Linux archive through mise

Linux x64 glibc installation SHALL use the public GitHub backend in mise.
The release archive name and contents SHALL allow platform selection and
expose the runnable Azami executable after extraction.

#### Scenario: Install from GitHub through mise

- **WHEN** a user on the supported Linux target selects the Azami GitHub repository in mise
- **THEN** mise selects the Linux archive from the stable release and exposes the `azami` command without a separately maintained registry entry
