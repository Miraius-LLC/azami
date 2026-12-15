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

The executable reports argument, server, readiness, and output failures
consistently. [Work and check failure classification](../define-work-check-failures/proposal.md)
tracks execution paths that are still pending.
