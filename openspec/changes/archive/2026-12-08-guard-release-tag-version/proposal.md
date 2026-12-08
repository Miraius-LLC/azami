# Guard release tag versions

## Why

A release tag names the version that downstream users install. A tag that
disagrees with the committed Cargo version files can publish a misleading
release, even when the workspace checks pass.

## What Changes

- Check release tags during pre-push and report version mismatches in English.
- Run the version check on tag-only pushes without using the shared workspace
  check queue. Keep the existing workspace check selection for branch updates.

## Capabilities

### New Capabilities

- `release-tag-version` governs release tag version matching before a push.

## Impact

The Git pre-push hook and `xtask` gain a release version check. The version
sources are the workspace version in `Cargo.toml` and its package entries in
`Cargo.lock` at the commit being pushed.
