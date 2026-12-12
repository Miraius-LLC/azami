## Why

Users need ready-to-run Azami binaries and a way to verify each
download before using it.

## What Changes

- Publish Azami archives and SHA-256 checksums for x86-64 Linux and Apple
  Silicon macOS. Document how to verify and install the binaries.
- Keep the existing source-built Homebrew formula available to users who
  have access to the source repository.

## Capabilities

### New Capabilities

- `release-distribution`: Defines the binary assets attached to GitHub Releases.

## Impact

The release workflow and release guide change. Builds and source installs
keep using the existing Rust workspace.
