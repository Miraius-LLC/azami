## Why

Claude windows can have persistent helper processes in their foreground group. Counting every process as a possible conversation owner delays or prevents seat restoration after Herdr restarts.

## What Changes

- Verify the already qualified foreground owner during background observation of a restored window.
- Reject additional foreground entries named `claude` or `codex` in the Herdr process list.
- Preserve the existing owner checks and separate delivery verification.

## Capabilities

### Modified Capabilities

- `plugin-host-services`: Clarify how the bundled Herdr observer verifies a seat with background helpers in the foreground process group.
