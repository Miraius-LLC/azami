## REMOVED Requirements

### Requirement: Keep private Homebrew releases on source builds

**Reason**: The public Homebrew channel installs verified release archives.
**Migration**: The first eligible public release replaces the provisional
source formula. Private and prerelease builds leave the tap unchanged.

## ADDED Requirements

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
