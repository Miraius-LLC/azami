## Why

Herdr 0.9.5 can run in a named `main` session while its unnamed default
socket is absent. Azami setup overlooks the running session and skips the
Worker service.

## What Changes

- Share implicit Herdr socket selection across setup, Worker service
  installation, and Worker startup.
- Use the named `main` socket when the unnamed socket is absent and the
  `main` socket exists. Keep explicit and saved selections authoritative.

## Capabilities

### Modified Capabilities

- `service-autostart`: Keep setup detection and service registration aligned
  with Worker startup for Herdr's named `main` session.

## Impact

Bundled Herdr Worker provider, Worker service planning, and configuration
documentation.
