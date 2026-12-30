# Use enrolled Nodes for daily operations

## Why

One approved machine registration should be enough to create, inspect, and
operate a Team. Several everyday commands still require a separate
deployment-wide Operator credential when the caller has no seat. That
credential can also approve or revoke a Worker remotely.

## What Changes

- Use the enrolled Worker for first Team creation and read-only
  inspection from a verified unseated window on Linux, macOS, and native
  Windows. Keep seated Team operations
  under their existing Member and coordinator authority.
- Scope the unseated view to the requesting Node's windows and Teams whose
  original creation is attributable to that Node. Use the same reads in the
  CLI and Picker.
- Use `azami node add SERVER` as the single Node registration command.
  Setup displays that command. Remove `login --with-worker` and `worker join`.
- Keep approval, revocation, and reset on the protected Server
  administration entry point. Use enrolled Node authority for
  `member move MEMBER` from the destination window.
  Retire cross-Team broadcasts and public Operator rebind.
- **BREAKING** Ship Server, Worker, and CLI together. Remove the Operator
  credential selection, retired CLI forms, and public administration RPCs
  and HTTP routes. Keep reads of authorized retained Team records, Member
  announcements, and verified same-seat reconnect.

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

CLI commands, setup and configuration diagnostics, Picker, the native
Windows Worker and CLI caller boundary, local administration, Formation
admission, and storage queries for Team provenance.

The [consolidated input-expiry contract](../../specs/formation-run-lifecycle/spec.md)
owns settlement of unresolved admitted input and its status display.
