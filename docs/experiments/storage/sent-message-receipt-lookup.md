+++
date = "2026-12-21"
topic = "storage"
trial_kind = "diagnosis"
title = "Bound compact Receipt lookups in sent Message lists"
status = "Adopted"
reason = "The indexed fallback recovered compact Receipts without growth in measured read work as unrelated history increased from 1,024 to 16,384 Events."
+++

# Bound compact Receipt lookups in sent Message lists

## Preregistration

Compare the sent-list SQL on the same SQLite and PostgreSQL fixtures before
and after adding an indexed fallback for compact Receipts. Count SQLite VM
steps and inspect PostgreSQL plans. Run both recent and unresolved views.
Vary the number of unrelated Ledger Events while holding the candidate
Messages and the bounded recipient search constant. The exact-ID path must
stay indexed. Adding unrelated history must avoid proportional work, and the
fallback must never scan the full Ledger. Existing stage and recipient
validation must hold on both databases.

## Conditions

Baseline revision `d6257deb8873027823aab0429b4de2a7e4e8c2d5`.
Use isolated, synthetic fixtures with the production indexes and one sent-list
statement per read. Measure work counts, independent of wall-clock noise.

The candidate SQL and shared classification fixture are in
`packages/storage/src/ledger/messages/sent.rs` (Git blob
`1ea395c0b1617c1c5b0aa2c85e3142b97632d51c`). The measurement used
`statement` for both versions and loaded `CLASSIFICATION_FIXTURE` with
its Ledger index. The fixture excludes expired notices to isolate the
Receipt lookup from the separate expiry query. It adds 1,024 or 16,384
Ledger Events starting at sequence 1,000, with one in sixteen assigned to
the fixture recipient Team. Each cohort runs baseline A/A and candidate
three times for each view. SQLite 3.55.0 ran in memory on an Apple M5 Pro
with macOS 27.3. PostgreSQL 19.0 ran in a disposable Linux x86-64
cluster. Background load was not recorded. Wall-clock time is not used.

## Results

| View | SQLite VM steps, before → after (median) | PostgreSQL local blocks hit or read, before → after |
| --- | ---: | ---: |
| Recent | 4,781 → 4,839 | 14 → 19 |
| Unresolved | 7,970 → 7,184 | 101 → 106 |

The counts were identical at both history sizes. Warm baseline repetitions
were identical. SQLite's first samples differed from the warmed samples
by 34 VM steps for recent and 40 for unresolved on the baseline. PostgreSQL
used two bounded sequence index lookups on the candidate, visiting about
117 rows in total per read across them, and retained the exact Event ID
lookup. The count is approximate because the plan reports per-loop means.
SQLite's plan used the existing recipient Team and sequence index.

The first prototype used a per-recipient `LIMIT 256` with only a lower
sequence bound. PostgreSQL planned a bitmap scan of about 516 rows per
fallback, then sorted them before applying the limit. That prototype was
stopped because row visits could grow as history grew.

Originals:

- [Matched work counts](fixtures/sent-message-receipt-lookup/work.tsv),
  SHA-256 `b04c83bb67964fe2094116992819980dd02bc9c17f4604b7cd0ed88e1fc347a2`.
- [Limit-only plan extract](fixtures/sent-message-receipt-lookup/limit-only-plan.json),
  SHA-256 `a89827ca2ccd650365f81622a7616f82c3e2f577ef6e961fc1f5946571c4e874`.

## Release integration

Repeated the same work-count comparison on release integration baseline
`dfd883285de72ef5da804cf3f930cece5e0fd34f` and candidate
`d3ff29c90dec99b14af4593f78e114ca129bba92`. This branch also projects the
Node that may still report an outcome. The query preserved that field.
Both history sizes gave the same counts.

| View | SQLite VM steps, before → after (median) | PostgreSQL local blocks hit or read, before → after |
| --- | ---: | ---: |
| Recent | 5,087 → 5,142 | 14 → 19 |
| Unresolved | 8,400 → 7,616 | 101 → 106 |

The warmed baseline samples were identical in both backends. PostgreSQL
again examined about 117 rows across two bounded fallback lookups per
read. The shared classification regression passed on SQLite and on
disposable PostgreSQL 19.

[Release work counts](fixtures/sent-message-receipt-lookup/release-work.tsv)
SHA-256 `89792ebd74488006143977db3eea78fe3f4000b157666b3ca107eab3af7e2375`.

## Decision

Use the existing exact Event ID lookup first. When it misses an admitted
legacy notice, check for a compact Receipt in the recipient Team within
1,024 Ledger sequence positions after Message registration. Classify each
candidate once so multiple output columns do not repeat the fallback. Both
backends recognize the matching compact Receipt in the fixture, exclude
it from the unresolved count, and keep unrelated evidence unconfirmed.
The query work counts are fixture-specific and can vary by planner and
workload.

## Revisit conditions

Compact Receipts outside the bounded interval remain unconfirmed. Revisit
if a confirmed case falls outside it. Compare the same two views on a
dense recipient Team with the corresponding Receipt distance and preserve
the indexed bound. Reopen the limit-only approach only if both backends
bound visited rows before sorting on that fixture.
