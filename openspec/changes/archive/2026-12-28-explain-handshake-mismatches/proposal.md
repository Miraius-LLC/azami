## Why

An incompatible handshake currently requires the operator to inspect both installations. The received wire range can often identify the older component.

## What Changes

- Identify the older component when valid wire ranges are disjoint.
- Name unavailable capabilities separately and give a version check when the direction is unknown.

## Capabilities

### Modified Capabilities

- `cli-failures`: Report what the handshake establishes and where to run the version check.

## Impact

Localized diagnostics and recovery guidance. No wire, admission, exit status, retry safety, or JSON field changes.
