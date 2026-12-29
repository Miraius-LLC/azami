# Proposal

## Why

Seated agents need concise, role-specific Azami instructions that can be installed and updated with the executable. A generic guide alone does not distinguish coordinating work from carrying out a bounded Task, while globally available implicit skills can activate during unrelated work.

## What Changes

- Bundle two skills: `azami-coordinator` and `azami-member`, with clear role descriptions and explicit-only invocation controls.
- Add `azami skills install/show/read/uninstall` under Advanced, matching hooks install. Install both skills for detected supported local providers by default; allow explicit provider selection. Support only separate standard personal roots; reject special layouts before changes.
- Track ownership, content revision and hashes; reuse install for safe updates and preserve user edits and foreign files. Retain edits and interrupted updates. After successful installation, discard only completed backups verified against bundled skill history.
- Install a short entry point per role and serve its canonical English body from the running binary. Replace the unimplemented guide-seated-agents stage-3 `--skill` proposal with `skills read`; no alias is needed for an unreleased command.
- Reuse the lightweight fresh-agent trials with role selection, coordinator handoff and outside-Run negative cases, distinct delivery/display/installed conditions, and second-Task/post-compaction recovery.

## Capabilities

### New Capabilities

- `agent-skill-installation`: Local installation, version inspection, safe updates/removal and canonical role-skill display.

### Modified Capabilities

The pending guide-seated-agents artifacts in this candidate are reconciled to skills read and these canonical bodies; they retain ownership of delivery and help integration. Do not maintain two guide bodies.

## Impact

CLI/clap, bundled instruction assets, provider discovery adapters, ownership metadata, localized status/failures and agent integration documentation. Requires the Task/noun cutover and member current. No provider configuration, hooks, MCP registration, network download, credential change or runtime lifecycle change. Only proposal artifacts and TODO are edited here; actual skill roots remain read-only.
