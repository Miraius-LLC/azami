# Proposal

## Why

Windows users currently have to start the enrolled Azami Worker manually
after each sign-in. A login task can start it automatically in the user's
interactive session, where its existing Credential Manager entry is available.

## What Changes

- Expose Worker install, status, restart and uninstall on Windows.
- Register one owned, limited Task Scheduler login task and reuse the Windows
  Worker startup, enrollment and trust paths.
- Document enrollment and the service lifecycle in the Windows getting-started
  instructions.

## Capabilities

### Modified Capabilities

- `service-autostart`: Add the Windows Worker login lifecycle and its ownership,
  readiness and shutdown requirements.

## Impact

This affects the Windows CLI, local Worker control and Task Scheduler.
Server services, Server RPCs and Ledger formats are outside this change.
