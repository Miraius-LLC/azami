## Why

Claude windows can have persistent helper processes in their foreground group. Counting every process as a possible conversation owner delays or prevents seat restoration after Herdr restarts.

## What Changes

- Verify the already qualified foreground owner during background observation of a restored window.
- Preserve the current rejection rules for conflicting agents and unverified, changed, or ambiguous owners.

## Capabilities

### Modified Capabilities

- `plugin-host-services`: Clarify how the bundled Herdr observer verifies a seat with background helpers in the foreground process group.
