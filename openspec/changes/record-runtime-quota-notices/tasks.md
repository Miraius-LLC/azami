Remove `skip_specs` from `.openspec.yaml` when adding the spec delta.

## 1. Record evidenced quota rejections

- [ ] 1.1 Accept quota evidence only for an explicit runtime rejection
  matched to the current session binding. Silence, timeout, high account
  usage, and earlier bindings do not qualify. Usage may accompany a
  verified rejection as advisory context. Record an authorized notice
  with typed reason and provenance in ledger-backed status or inbox.
  Exclude credentials and raw provider responses. Do not change Receipt
  stages, authorize another input attempt, or switch accounts.
- [ ] 1.2 Record the affected Member's provider quota block. Retain only
  the supplied resume-time field, including its display text and an
  absolute timestamp if resolvable. Cover missing or unresolvable resume
  time, stale session binding, and absent rejection in fixtures. Pushed
  notices can supplement the durable record.

Sources: `add-message-delivery` task 2.5, **Report quota exhaustion from
session-bound rejections**, and **Record the Member quota block and
available resume time**. The
[existing Receipt and binding fixtures](../../../apps/azami/tests/worker_receipts.rs)
cover the evidence that remains separate from quota classification.
