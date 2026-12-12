## Why

The public Homebrew tap needs to install the same verified binaries as the
GitHub Release. The source formula previously required SSH access and built
Azami with Cargo on each installation machine.

## What Changes

- Publish the Homebrew formula after both stable release archives and their
  SHA-256 checksums are available.
- Install the matching archive over public HTTPS for Apple silicon macOS or
  x86-64 Linux.
- Replace the source formula and preserve forward-only tap updates.

## Capabilities

### Modified Capabilities

- `release-distribution` covers the archive-backed Homebrew formula and
  its publication conditions.
