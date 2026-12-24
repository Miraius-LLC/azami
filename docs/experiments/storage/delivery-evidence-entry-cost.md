+++
date = "2026-12-20"
topic = "storage"
trial_kind = "latency"
title = "Measure the history cost of separating Delivery evidence"
status = "On hold"
reason = "Team-only replay reduced the measured history cost on both backends. Complete evidence lookup and writes were outside the probe."
revisit_when = "Repeat the same synthetic mixes through full scoped operations on both backends and require writer-hold gains beyond A/A with unchanged outcomes and identities."
+++

# History cost of separating Delivery evidence

The probe in `3bae5e83` used `efc343bd` and the same Event decoder,
replay, ordered query and index in both arms. A test-only table contained
Team facts without Delivery evidence. It checked current seats and
placement IDs, Team name, open Task selection, and replayed Message, Task
and Result transitions. The disposable SQLite and PostgreSQL 19 runs
used a Linux test build, a single test thread, warm plans and warm pages.
All 20 backend, Team and operation cohorts finished. Each contained five
A/A and ten alternating-order A/B pairs.

| Synthetic Team | Rows, full → Team only | Logical Event bytes | PostgreSQL serialized KiB |
| --- | ---: | ---: | ---: |
| Large | 30,639 → 6,291 | 6,874,694 → 1,311,096 | 8,809 → 1,711 |
| Medium | 19,377 → 6,315 | 7,205,110 → 4,016,636 | 8,361 → 4,355 |

For the large Team, PostgreSQL Message Submit median transaction scope
was 621.6 → 88.0 ms. Its median paired difference was 516.4 ms, above
the maximum A/A difference of 331.0 ms. The SQLite arm was 840.8 →
160.3 ms, with a paired difference of 697.0 ms and A/A spread 385.1 ms.
Write-phase timing ends at rollback of the read-only probe. PostgreSQL
serializer output was measured separately with `EXPLAIN`; its residual
includes driver and scheduling time. Timings depend on machine and
payload mix.

**Decision.** Use the row and byte deltas as design input. Keep the
split on hold until full evidence reads, writes and input admission can
be included in both backend comparisons.

**Revisit.** Repeat the synthetic mixes with unchanged seat validation,
Command replay, Delivery and Receipt identities. Require writer-hold
gains beyond A/A on the same full entry points.

Original samples in `3bae5e83` have SHA-256
`759786116bdefdff22ef9743b4323763b09c6d3d9c2e4e3b8ececfa8fbb76829`.
The per-operation summary has SHA-256
`b98c7f6f1408498cd45b7b4f604b58597d88117c272da5f9a1203fd7f9056f2c`.
The maintainers can locate the originals by these digests.
