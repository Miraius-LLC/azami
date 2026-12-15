## Why

An output failure after a Task write can leave the caller unsure whether to submit again. Hook settings failures also hide the provider and the reason that stopped an edit.

## What Changes

- Identify completed Task writes and show a read-only inspection command when rendering their responses fails.
- Identify the provider and safe local cause of a receipt hook settings failure, retaining partial-update guidance.

## Capabilities

### Modified Capabilities

- `cli-failures`: Completed Task writes and local receipt hook settings failures provide actionable diagnostics.

## Impact

Changes are limited to CLI reporting, localization, and tests. RPCs and settings edit semantics stay the same.
