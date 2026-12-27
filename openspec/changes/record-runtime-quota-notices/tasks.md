Remove `skip_specs` from `.openspec.yaml` when adding the spec delta.

## 1. Record evidenced quota rejections

Sources: `add-message-delivery` task 2.5, **Report quota exhaustion from
session-bound rejections**, and **Record the Member quota block and
available resume time**. The
[existing Receipt and binding fixtures](../../../apps/azami/tests/worker_receipts.rs)
cover the evidence that remains separate from quota classification.

The remaining qualification is in the [next-release verification list](../../../docs/roadmap/v0-0-3.md#next-release-verification).
