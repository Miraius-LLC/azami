## Why

Checksums detect damaged downloads, but users also need to establish which
workflow built a public release archive. A shared configuration diagnostic can
also expose the user's home directory when pasted into an issue.

## What Changes

- Publish GitHub build provenance for the two public release archives and
  document how to verify their repository, workflow, and release tag.
- Abbreviate the current home directory in shared configuration diagnostics and
  retain the file name, location, and recovery guidance.
- Identify synthetic credentials and digests in the integration test fixtures.

## Impact

This affects GitHub release CI, the release guide, and the display of
configuration failures. Configuration file lookup, failure codes, and the JSON
schema remain unchanged.
