# Proposal

## Why

The standing managed Worker uses two processes so local Receipts survive
child replacement. An isolated single Worker used 17.02 MiB less PSS on
Linux, but a stop/start lost every Receipt sent during the gap. A
same-PID exec prototype kept the listener and its lock on macOS and
Linux and acknowledged all queued hooks during a controlled 300 ms pause.

## What Changes

- Run one process for an owned managed Worker on macOS and Linux.
  Keep the ordinary install, status, restart, and uninstall entry points.
- Preflight a pinned candidate, quiesce delivery input, and replace the
  running executable without closing the hook listener. Keep the old
  image until the candidate has proved readiness.
- Reuse the durable Receipt spool and the direct delivery reconciliation
  contract across a fresh Worker generation. Report recovered, still
  reconciling, and stopped outcomes accurately.
- Convert an existing two-process registration once during a planned
  stop/start, after its input and accepted Receipts settle. A running
  legacy service remains active when install explains the conversion.
- Implement single-process startup first, then in-place replacement.
  Deploy both stages together. Keep the Windows foreground route.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `service-autostart`: define readiness, continuous Receipt intake,
  compatible conversion, and recoverable failure of a managed Worker
  replacement.

## Impact

The Worker service entry, Unix Receipt listener and activation state change.
The proposal reuses registered credentials, the current Server RPCs,
the Ledger, and the provider observation boundary. The proposed lifetime
decision is recorded in [ADR 0019](../../../docs/adr/0019-replace-workers-in-place.md).
