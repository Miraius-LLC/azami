## Why

Codex's standard per-skill enablement entries currently stop Azami skills
installation and status, even when they select a different skill. Successful
fresh installs also leave empty staging directories that status reports as backups.

## What Changes

- Read Codex's local per-skill rules and keep checking the standard personal layout.
- Report disabled Azami skills in status and refuse an install targeting disabled Codex skills without changing the user's settings.
- Remove empty staging directories owned by the completed operation and show retained paths only when they contain material or need inspection.

## Capabilities

### Modified Capabilities

- `agent-skill-installation`: Respect local Codex skill enablement and report meaningful backups.

## Impact

Affects local skills preflight and output. No protocol or configuration writes are introduced.
