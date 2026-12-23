# Proposal

## Why

Starting v0.0.3 with a remote Server's previous deployment file can first
reject retired credentials and then reject the missing enrollment settings.
Operators need both corrections while the previous Server is still running.

## What Changes

- Report the retired credential settings and all independently detectable
  TLS and enrollment prerequisites in one refusal.
- Add `azami server check-config` to validate the staged deployment and
  its mounted files without starting the Server.
- Document how to run the check with the staged image before stopping the
  old Server, and how to mount the private enrollment runtime directory.

## Capabilities

### New Capabilities

- `server-configuration-preflight`: Validate and explain a staged Server deployment before replacement.

### Modified Capabilities

None.

## Impact

Server configuration loading and startup, the Server CLI and diagnostic
catalogs, the container replacement procedure, and integration tests.
