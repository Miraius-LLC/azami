## Why

People and scripts need to distinguish command failures and identify a safe
next step without interpreting diagnostic prose.

## What Changes

- Define stable CLI failure codes, process statuses, retry guidance, and next commands.
- Use a shared failure report for terminal diagnostics and JSON serialization.
- Apply the report to the executable's existing failure paths.

## Capabilities

### New Capabilities

- `cli-failures`: Typed CLI failure reporting.

## Impact

The executable reports argument, server startup, and unavailable-command
failures consistently. The foundation defines check and interruption
categories for later command work. Output-mode selection stays open.
