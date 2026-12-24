+++
date = "2026-12-21"
topic = "storage"
trial_kind = "diagnosis"
title = "Bound compact Receipt lookups in sent Message lists"
status = "Adopted"
reason = "Shared indexed ranges reduced dense lookup repetitions from 2,000 to one while preserving the exact unresolved total."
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

## Dense legacy outbox follow-up

### Preregistration

Hold recipient Ledger history at 2,048 contiguous Events in one Team and
vary the sender's admitted legacy notice count through 32, 128 and 512.
Every eighth notice has a matching compact Receipt; the rest have no
Receipt. Compare the exact-ID baseline to the candidate on the recent
and unresolved views. Use SQLite VM steps and a separate instrumented query
to count fallbacks. Use PostgreSQL plan loops, rows visited and local
buffers. Repeat each condition three times. Check the returned unresolved
total, including when only the first 20 entries are returned. The
per-notice sequence cap must hold even in the dense case. Report
request cost growth across candidate counts without implying a fixed
request-level ceiling.

### Results

The dense follow-up used the same SQLite 3.55.0 and disposable PostgreSQL
19.0 setup as the earlier comparison. It uses release boundary-test
revision `2fe9a68a3`, with the same production SQL as the prior
candidate. All three samples in every cohort agreed on query results,
fallback counts and PostgreSQL buffer counts. SQLite step counts varied
slightly with statement preparation. Timings were not measured.

| Legacy notices | Unresolved SQLite VM steps, before → after (median) | Unresolved PostgreSQL local blocks, before → after | Candidate fallback calls / approximate PostgreSQL rows visited | Unresolved total, before → after |
| ---: | ---: | ---: | ---: | ---: |
| 32 | 12,226 → 206,727 | 161 → 588 | 32 / 32,772 | 32 → 28 |
| 128 | 45,271 → 823,005 | 1,026 → 2,704 | 128 / 131,087 | 128 → 112 |
| 512 | 178,519 → 3,289,053 | 4,122 → 12,211 | 512 / 524,349 | 512 → 448 |

The recent view made 20 fallbacks in every candidate cohort on both
backends. At 512 legacy notices, its SQLite VM steps were 14,337 → 137,210
and PostgreSQL visited approximately 20,483 rows across those lookups.
The unresolved view still returns at most 20 rows but counts each
unresolved candidate. Each fallback search covers at most 1,024 sequence
positions. This bounds the lookup for one notice, while total read work
grows with admitted legacy notices missing an exact-ID Receipt. The
PostgreSQL visit counts use rounded per-loop plan statistics.

The shared regression accepts a compact Receipt at offset 1,024,
keeps a Receipt at offset 1,025 unconfirmed, and prefers the exact-ID
Receipt when both forms exist. The offsets use global Ledger sequence
positions. Historical incident offsets were unavailable to this seat.

[Dense work counts](fixtures/sent-message-receipt-lookup/dense-work.tsv),
SHA-256 `289b22ed864446d463941f64a5852cc46b6ed67cd99d2c9b46f339baab84bdf3`.

## Overlapping Receipt ranges

### Preregistration

Measure both views at 0, 20, 200 and 2,000 admitted legacy notices with
no exact ID on a dense recipient Team. Compare the exact-ID baseline,
the per-notice fallback, and shared overlapping ranges. Keep exact
unresolved counts and the 1,024-position bound for each match. Measure
Ledger range scans, SQLite VM steps, PostgreSQL local blocks, and elapsed
query time. Accept shared ranges if they remove repeated Ledger visits
in dense cohorts without weakening the count or matching unrelated
Receipts. Record sparse and empty costs separately.

### Conditions

The same machines and databases as above ran this follow-up. Source was
`dfd88328` for exact-ID-only, `493c05f5a` for per-notice compact
lookup, and the shared-range candidate (sent.rs Git blob `829de8ada2d2ebea4602f42a7bd81f429978383b`).
The synthetic Team held 4,096 contiguous Events. Every eighth notice
had a compact Receipt 700 sequence positions after its Message. Each
cohort used three warm measurements with one SQL statement and no
network time. SQLite elapsed time covered query and row fetch without
the VM progress handler. PostgreSQL elapsed time came from EXPLAIN
ANALYZE with per-node timing disabled. Buffer counts are local to the
disposable fixture. Collocated activity was not tracked.

### Results and decision

Each cell shows the medians for exact-ID-only / per-notice / shared.
Recent lists do not report an unresolved total.

| Notices | View | Range scans | SQLite VM steps | PostgreSQL local blocks | SQLite ms | PostgreSQL ms | Unresolved total |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | Recent | 0 / 0 / 0 | 61 / 75 / 79 | 0 / 0 / 0 | 0.005 / 0.007 / 0.005 | 0.083 / 0.067 / 0.159 | — |
| 0 | Unresolved | 0 / 0 / 0 | 79 / 93 / 97 | 0 / 0 / 0 | 0.005 / 0.005 / 0.006 | 0.130 / 0.114 / 0.137 | 0 / 0 / 0 |
| 20 | Recent | 0 / 20 / 1 | 5,481 / 128,289 / 14,443 | 43 / 323 / 57 | 0.040 / 0.776 / 0.111 | 0.309 / 1.831 / 0.493 | — |
| 20 | Unresolved | 0 / 20 / 1 | 8,083 / 129,543 / 15,761 | 101 / 362 / 96 | 0.057 / 0.722 / 0.124 | 0.400 / 2.489 / 0.561 | 20 / 18 / 18 |
| 200 | Recent | 0 / 20 / 1 | 8,721 / 131,516 / 18,164 | 67 / 387 / 83 | 0.064 / 0.776 / 0.149 | 0.361 / 1.946 / 0.530 | — |
| 200 | Unresolved | 0 / 200 / 1 | 70,255 / 1,285,308 / 90,987 | 2,002 / 4,685 / 1,621 | 0.357 / 8.194 / 0.673 | 4.069 / 19.506 / 4.454 | 200 / 175 / 175 |
| 2000 | Recent | 0 / 20 / 1 | 41,121 / 163,916 / 51,867 | 127 / 473 / 145 | 0.294 / 1.090 / 0.509 | 0.636 / 2.395 / 0.953 | — |
| 2000 | Unresolved | 0 / 2,000 / 1 | 692,158 / 12,842,547 / 842,601 | 16,080 / 49,351 / 16,122 | 3.738 / 94.362 / 7.301 | 17.916 / 187.558 / 96.525 | 2,000 / 1,750 / 1,750 |

Use shared ranges. For each recipient Team, consecutive windows that
overlap or touch form one interval. Each indexed read runs once per
interval. The final match still requires the same Team and full
Delivery ID within the original Message's 1,024-position window.
This preserves the exact total while avoiding repeated visits to the
same dense history. Sparse windows can still require one indexed
lookup per candidate. Retain the matching tests when revisiting the
remaining PostgreSQL work at large candidate counts.

The shared fixture includes a matching Receipt just outside its own
window but inside the merged range, and a valid Receipt for a different
Delivery in the same Team. Neither changes the original notice's
unresolved state.

[Matched work counts and elapsed times](fixtures/sent-message-receipt-lookup/shared-ranges-work.tsv),
SHA-256 `11ef46080c120aca78f4037fbc08d5e78c22bc85993d937fbbaadc3623856531`.

### Indexed notice lookup probe

A December 21, 2026 exploratory arm at `24a5bb26b` used unique IDs
to look up the notice and Message for each compact Receipt. It used
the 2,000-notice unresolved cohort above. Both backends still scanned
one range and returned an unresolved total of 1,750 in all three
samples.

| Backend | Recorded work per sample | Elapsed range (ms) |
| --- | --- | ---: |
| SQLite | 818,477 VM steps | 5.816–6.275 |
| PostgreSQL | 17,162 local blocks | 70.244–73.419 |

The original comparison arm used 16,122 PostgreSQL local blocks.
Keep the join against the already selected candidates. The indexed
variant increased PostgreSQL buffer work in the only tested cohort.
The separate probe does not qualify an elapsed-time improvement
under matched load. The restricted sample file has SHA-256
`d744a706c0d1042204e203f99da9e3d837d76b9638ec579fa4751c5b47c84ad3`.
