## Why

An output failure after a Task write or Team creation can leave the caller unsure whether to submit again. Hook settings failures also hide the provider and the reason that stopped an edit.

## What Changes

- For completed Task writes and Team creations, show a read-only inspection command when rendering their responses fails.
- Identify the provider and safe local cause of a receipt hook settings failure, retaining partial-update guidance.

## Capabilities

### Modified Capabilities

- `cli-failures`: Explain completed Task and Team writes when output fails. Identify the cause of local receipt hook settings failures.

## Impact

Changes are limited to CLI reporting, localization, and tests. RPCs and settings edit semantics stay the same.
