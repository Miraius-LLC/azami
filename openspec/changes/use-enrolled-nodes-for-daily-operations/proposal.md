# Use enrolled Nodes for daily operations

## Why

One approved machine registration should be enough to create, inspect, and
operate a Team. Several everyday commands still require a separate
deployment-wide Operator credential when the caller has no seat. That
credential can also approve or revoke a Worker remotely.

## What Changes

- Use the enrolled Worker for first Team creation and for read-only
  inspection from a verified unseated window. Keep seated Team operations
  under their existing Member and coordinator authority.
- Scope the unseated view to the requesting Node's windows and Teams whose
  original creation is attributable to that Node. Use the same reads in the
  CLI and Picker.
- Make one Worker enrollment the ordinary machine setup. Move approval and
  revocation exclusively to the existing protected Server administration
  entry point.
- **BREAKING** Retire the deployment-wide Operator mode for daily commands,
  along with CLI and remote paths that use that credential to approve
  enrollment or revoke credentials. Keep authorized reads of retained
  Ledger data and explicit, bounded recovery paths.

## Capabilities

### New Capabilities

- `node-enrollment-administration` — one approved machine enrollment and a
  Server-local boundary for approval and revocation.

### Modified Capabilities

- `formation-command-entry` — scope unseated inspection and preserve
  verified Member command admission.
- `formation-run-lifecycle` — create Teams through enrolled or existing
  coordinator authority and keep recovery scoped to a Team.
- `herdr-formation-picker` — use the same authorized views and setup
  guidance as the CLI.

## Impact

CLI commands, setup and configuration diagnostics, Picker, enrollment
administration, Formation admission, and storage queries for Team
provenance. Deployment-wide Operator announcements and recovery need a
replacement or an explicit retirement decision before rollout.
