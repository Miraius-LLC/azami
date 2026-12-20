## Why

Receipt history can put the current Member seats far down in Team status. The
systemd configuration path diagnostic also suggests changing the shell
environment when the affected Worker unit may already be registered.

## What Changes

- Show current Member seats before Receipt history in terminal Team status.
- Give systemd users separate recovery guidance for a registered unit and
  a new installation.

## Capabilities

### New Capabilities

- `team-status-layout`: Order current seats before Receipt history.

### Modified Capabilities

- `service-autostart`: Explain recovery from an unsafe systemd configuration
  ancestor for existing and new units.

## Impact

The Team status formatter and the English and Japanese service diagnostics
change. The status JSON and service validation contracts stay the same.
