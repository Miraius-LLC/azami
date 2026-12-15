## Why

The CLI can render check failures, work interruptions, and unavailable
commands using its shared failure report. These classifications have
report-level coverage, but no current command invokes the variants
documented here. Connecting them to real outcomes requires executable
coverage of retry safety and the next action.

## What Changes

- Distinguish failing completed checks from timeouts and resource
  exhaustion when work commands expose those outcomes.
- Report recognized but unavailable commands with command-specific help
  when the executable exposes that path.
- Preserve the shared terminal and JSON failure contract from
  [define-cli-failures](../archive/2026-12-15-define-cli-failures/proposal.md).

## Capabilities

### Modified Capabilities

- `cli-failures`: Extend the active command paths that use the existing
  shared failure classifications.

## Impact

This follow-up depends on the relevant command entry points. It preserves
the v0.0.2 argument, server, readiness, and output failure paths.
