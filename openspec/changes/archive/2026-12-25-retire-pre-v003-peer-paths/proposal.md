## Why

The v0.0.3 fresh-Ledger cutover deploys matching Server, Worker, and
CLI builds. Some paths still turn missing peer support into a successful
older operation and can hide a difference in scope, input fencing, or
recorded evidence.

## What Changes

- **BREAKING** Retire old-peer fallback for shared seated reads, writes,
  and explicit Task waits on Unix (E1–E3). Keep current independent
  Operator and non-Unix paths and the existing retired RPC responses.
- **BREAKING** Require the current Team member overview on full status
  reads that use it (F). Preserve limited views, recipient-only lookups,
  and Operator Team name resolution.
- **BREAKING** Reject the old supplied seating intent before a write
  (G). Preserve replay of current requests and stored intent digests.
- **BREAKING** Require the current fenced offer and related Delivery
  capabilities for native input (H1–H3). Keep the existing Receipt stream,
  observation, heartbeat, and manual operation available within their
  current authority.
- Stop emitting weaker Delivery records solely to keep an old Ledger
  reader active (K). Keep current event gates and decoding of records
  already written to the v0.0.3 baseline.

- **BREAKING** Stop replaying Report v1 envelopes and the retired
  unnamed Team, standalone seating, acknowledgement, and handover facts
  on the v0.0.3 baseline (L2). Preserve the records written by the first
  fresh-Ledger deployment.

## Capabilities

### Modified Capabilities

- `formation-cli`: shared seated Task and Team operations and Task wait.
- `formation-command-entry`: require shared entry at the retired boundaries.
- `run-member-status`: full status and scoped overview compatibility.
- `worker-connection`: native input negotiation and Subscribe.
- `message-delivery`: fenced offers, recovery, cancellation, and deferral.
- `run-ledger`: seating intent acceptance, Delivery event writes, and baseline replay.

## Impact

The changes affect CLI route selection, Server and Worker capability
checks, and the Ledger writer on SQLite and PostgreSQL. The release
candidate uses matching components and the existing fresh-Ledger
procedure in [ADR 0013](../../../../docs/adr/0013-fresh-ledger-release-cutover.md).

[Code enrollment stages 2 and 3](../2026-12-30-use-code-enrollment-only/tasks.md)
own credential workflows and legacy authentication removal, including
old Member authentication discovery and legacy rebind targets.

Keep the following as separate follow-up work: terminal markers and
managed host/child compatibility (M1–M2), hook and service migration
(M3–M4), and unversioned global configuration migration (O). Those
changes need their own terminal drain or configuration migration.
Keep the Delivery and observation codecs that the first fresh-Ledger
deployment can write (L3).
