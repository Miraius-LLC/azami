## Why

A Team close currently spends the full notice handoff budget even when no
recipient has a live Worker connection that supports direct delivery.

## What Changes

- After registering advance notices, skip the handoff wait when no notice
  recipient Node has a live connection whose current generation advertises
  direct delivery. Check recorded receipt state once before reporting
  unconfirmed Roles.
- Keep the existing wait for a live direct-capable Worker, including the
  interval between Handshake and Subscribe. Retain the final closure checks
  in both cases.
- Preserve the exact Team close command and its Command ID in outcome-unknown
  guidance, alongside read-only Team inspection.

## Impact

- Affected capabilities: `herdr-formation-picker` and `operation-guidance`.
- Ledger schemas, Events, RPCs and client deadlines are unchanged.

## Closure

Team close and notices commit together and return without waiting for receipts, including for connected recipients. The advance-notice and bounded wait design is retired.
