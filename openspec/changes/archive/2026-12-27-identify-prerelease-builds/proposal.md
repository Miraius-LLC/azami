# Proposal

## Why

Daily use of develop should provide evidence for a release, but the current version string cannot distinguish builds from different commits or local edits. Operators also need to identify the binary already running without restarting it.

## What Changes

This change closes after Stage 1 alone. Stage 2 is a separate follow-up,
not an unchecked task or archive prerequisite here.

### Stage 1: daily development use

- Set the workspace and its lock entries to `0.0.3-dev`.
- Show commit and clean/dirty/unknown state in development `azami --version`, preserving exact stable output and Git-free builds.
- Record server/Worker version and build identity with role, PID and startup time; document retained logs and unknown when unavailable.
- Reject dev publication, tag/version disagreement and workspace lock disagreement at the beginning of the release workflow, before any release creation.

### Stage 2: separate follow-up

RC support (`0.0.3-rc.1`), Docker metadata injection and prerelease/latest
checks are deferred. The workflow survey in design.md is retained as
input for that follow-up, not as Stage 1 acceptance criteria.

## Capabilities

### New Capabilities

- `build-identity`: Build identity in local version output and running process logs, including Git-free builds.

### Modified Capabilities

- `release-tag-version`: Require an early publication gate rejecting dev and mismatched tag/manifest/lockfile versions.
- `release-distribution`: Define the development version lifecycle.

## Impact

CLI version construction, binary build metadata, server/Worker launch logging, Cargo workspace versions, xtask release guards/tests, early release workflow validation and release documentation. No protocol, persisted Event, migration, authentication, or compatibility-version changes. Binary replacement and rollback procedures are owned by a separate effort. The existing archive Homebrew change supersedes the older private-source-formula requirement; this proposal does not restore that obsolete behavior.
