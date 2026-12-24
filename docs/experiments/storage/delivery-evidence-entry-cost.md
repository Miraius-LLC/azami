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
gains beyond A/A on the same full entry points, using the control and
write limits below.

Original samples in `3bae5e83` have SHA-256
`759786116bdefdff22ef9743b4323763b09c6d3d9c2e4e3b8ececfa8fbb76829`.
The per-operation summary has SHA-256
`b98c7f6f1408498cd45b7b4f604b58597d88117c272da5f9a1203fd7f9056f2c`.
The maintainers can locate the originals by these digests.

## Why consider a split

The [scoped single-table control](scoped-single-table-control.md)
already reduces the rows returned to replay. A separate table would
also keep unrelated Delivery volume out of the Team-only read and its
indexes. The trade-off is a fresh baseline and extra writer work. A
split by itself saves neither Event rows nor commits. Merging eligible
writes would be a separate experiment.

The isolated prototype through `ab8cbcdd6` used two append-only
histories in one database. Under the existing writer lock it allocated
one global sequence from the higher of the two tips and checked Event
identity and Command range membership across both tables. A Command
retry reconstructs the original result through its saved range. A
cross-Team Message keeps the sender's range, while its notice status
comes from the recipient's current snapshot, including later Receipts.
An evidence-only append advances the shared cursor.

Team-only reads can skip Delivery payloads. Decisions such as seat
withdrawal or Task closure still read the relevant evidence in the same
snapshot or writer transaction. Replay the ordered union when the
required evidence cannot be scoped. After an uncertain input grant,
reconcile against the durable admission for the original Delivery,
generation and exact Bind. Finding the grant returns its recorded
state without issuing another permission.

## Conditions for a full comparison

Compare the split with the scoped single-table control after removing
duplicate replay within a transaction. Use the same long histories on
SQLite and PostgreSQL 19, with reoffers, competing roots, unresolved
permissions and late Receipts. Use complete committed Message and Task
operations. Compare rows scanned and transferred, bytes, decode and
replay time, request latency and writer wait and hold p95. Before
sampling, set a minimum read benefit and the maximum increases in
successful SQL round trips, journal or WAL bytes and writer hold p95
per operation and backend. Include the cost of lookup keys, indexes and
cross-table checks. Keep the single-table design if the split misses
any limit or the required read benefit.

- Hold the eligible Delivery count fixed while increasing unrelated
  Nodes' evidence. Check the prepared reoffer plan and work for empty
  first and incremental scans and when fetching selected candidates.
  The first scan starts at zero and still seeks by Node and sequence
  range. Require a measured plan benefit within the write budget before
  adding an index.
- Compare coordinator and Member Inbox pages in full and open-only
  modes. After unrelated evidence is appended, verify unchanged rows
  and cursors. After relevant evidence is appended, match the control's
  details, original sequence order and next cursor. Resume the prior
  cursor and check for omissions and duplicates.
- Compare rollback, uncertain commit, concurrent writers and restart
  across both histories. Verify matching-build restore on both backends
  and refusal before writes in both directions for mismatched baselines
  before proposing a cutover.

The prototype reached ordered history and Command verification. The
full scoped-read and committed-write comparison remains unmeasured.
