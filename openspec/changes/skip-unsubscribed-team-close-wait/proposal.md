## Why

A Team close currently spends the full notice handoff budget even when no
recipient has an active Worker delivery subscription.

## What Changes

- After registering advance notices, skip the handoff wait when no notice
  recipient has a live Worker delivery subscription.
- Keep the existing wait when any recipient can receive offers, and retain
  the final closure checks and unconfirmed Role list in both cases.
- Offer read-only close reconciliation by Command ID to a seated Coordinator.

## Impact

- Affected capabilities: `herdr-formation-picker` and `operation-guidance`.
- Ledger schemas, Events, RPCs and client deadlines are unchanged.
