## Why

A Team close currently spends the full notice handoff budget even when no
recipient has a live Worker connection.

## What Changes

- After registering advance notices, skip the handoff wait when no notice
  recipient Node has a live Worker connection. Check recorded receipt state
  once before reporting unconfirmed Roles.
- Keep the existing wait for a live Worker, including the interval between
  Handshake and Subscribe. Retain the final closure checks in both cases.
- Preserve the exact Team close command and its Command ID in outcome-unknown
  guidance, alongside read-only Team inspection.

## Impact

- Affected capabilities: `herdr-formation-picker` and `operation-guidance`.
- Ledger schemas, Events, RPCs and client deadlines are unchanged.
