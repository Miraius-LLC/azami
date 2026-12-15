# Configure repository shipping policy

## Why

The shared resolver can load, validate, and explain policy settings.
Formation hosts and Candidate operations still need to apply those
settings to the selected definition, verification, and authorization.

## What changes

- Connect the version 1 Formation workflow overlay and optional Shipper
  Role to host validation and durable Run start.
- Apply eligible repository policy at a fixed Candidate base and enforce
  context-specific locks, review requirements, and check selection.
- Keep the policy decision separate from Candidate authorization and
  verified Git outcomes in [manual Integration](../2026-12-15-record-manual-integration/proposal.md).
  Automatic acceptance consumes effective policy there. It does not grant
  push permission or automate Git writes.
- Build on the released Formation definition, shared configuration, and
  Run lifecycle contracts when adding spec deltas.
