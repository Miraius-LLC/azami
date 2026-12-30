## Why

Closing input at the Worker name prompt can save the default and apply the setup plan. Setup needs explicit input before it proceeds at this prompt.

## What Changes

- Report the existing setup input-closed error when the name prompt receives end of input.
- Keep Enter and automatic consent for accepting the default.

## Capabilities

### Modified Capabilities
- `worker-display-name`

## Impact

Changes the setup prompt and its isolated terminal regression test.
