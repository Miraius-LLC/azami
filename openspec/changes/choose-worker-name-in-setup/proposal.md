# Proposal

## Why

People use Worker display names to identify machines in the Team directory, but choosing a name currently requires editing a deployment file. Setup can offer the OS machine name and let the person choose a recognizable label.

## What Changes

- Choose a display name during full setup, with the configured value or OS machine name as the default.
- Save the choice in the Worker configuration before enrollment guidance or service activation.
- Report the saved name and how to apply it to an existing Worker.

## Capabilities

### Modified Capabilities

- `worker-display-name` — Choose and save the existing display name through setup.

## Impact

Setup, Worker configuration editing, and the setup guide. Reuses the existing Worker handshake. CLI commands, arguments, enrollment, and the Ledger schema stay the same.
