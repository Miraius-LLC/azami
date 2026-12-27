# Design

## Context

Base `67cc2684` includes [shared command entry](../2026-12-28-share-formation-command-entry/proposal.md) and `06793289`. The
latter fixed the in-process cursor reset. `TaskWaitState::request` uses
the server token while paging and the last consumed page's sequence at
the tail. `consume` advances the page only after processing it. The same
invocation already avoids fetching consumed pages again at the CLI
boundary. However, the Server still reads and replays the full Team
history for each page, then reads and replays it again for nonempty
pages to authorize the retained-body query. This separates the
[Task wait cursor fix](../../../../docs/research/whole-system-review-2026-12-15.md#do-in-order)
from the remaining Server-side history reads and replays.
[Wait state](../../../../apps/cli/src/task_wait.rs#L112),
[prepared reader](../../../../apps/server/src/workers/formation_entry.rs#L853),
[report read](../../../../packages/application/src/run_reads.rs#L450).

## Source count

Count one application exchange per awaited PostgreSQL statement,
including BEGIN, advisory lock and COMMIT, on a healthy first attempt.
Pool checkout, implicit driver work, network handshakes and local pane
observations are outside this count. SQLite has analogous database
operations without network round trips. The
[existing counted fixture](../../../../docs/experiments/storage/shared-command-entry-counts.md)
independently records 38 before shared entry and 20 after it for a
first-page Result. This design ran no new measurement.

| Path at 67cc2684 | Calculation | PostgreSQL exchanges |
| --- | --- | ---: |
| Prepare the reader scope once | Worker SELECT + BEGIN + writer lock + registration SELECT + placement history SELECT + COMMIT | 6 |
| Open the prepared reader once | BEGIN + writer lock + registration SELECT + placement history SELECT + COMMIT | 5 |
| Initialized reader, empty page | BEGIN + registration SELECT + Team history SELECT + COMMIT | 4 |
| Initialized reader, nonempty page | Empty-page path plus a second BEGIN, registration SELECT, Team history SELECT, bodies SELECT and COMMIT | 9 |
| First Result page | Prepare + open + nonempty page | 20 |

Source anchors are [prepare](../../../../apps/server/src/workers/formation_entry.rs#L238),
[open and admission](../../../../apps/server/src/workers/formation_entry.rs#L690),
[placement load](../../../../packages/storage/src/ledger/member_entry.rs#L36),
[per-page and body storage boundaries](../../../../packages/storage/src/ledger/member_entry.rs#L214),
and [transaction modes](../../../../packages/storage/src/ledger.rs#L113).
The existing fixture attributes open to the body, so its 6 + 14 agrees
with the source decomposition of 11 + 9. The initialized reader checks
its bearer in memory and does not rerun prepare/open on a healthy page.
Reconnecting and renewing add setup costs. The static count does not
bound the number of history rows decoded in one SELECT.

## Options

Let K be the number of visits to a Task page, P the number of nonempty
pages, and G the number of bounded groups. These are source-derived
projections for ordinary successful reads with no reader replacement.
The example uses eight distinct Tasks and one page per visit.

| Option | Warm exchanges | First sweep, eight empty / Result on eighth | Decision |
| --- | ---: | ---: | --- |
| Current singleton pages | 4K + 5P | 43 / 48 | Reference. Retained bodies and a second authority replay on nonempty pages. |
| Metadata-only singleton | 4K | 43 / 43 | Removes unused bodies, but still repeats the authorization snapshot and history read for each Task. |
| Bounded same-Team metadata batch | 4G | 15 / 15 | Adopt. One registry check and one Team history read per group on the existing read transaction. |
| Batch plus a combined registration/history SQL query | 3G | 14 / 14 | Defer. One fewer exchange, with added backend-specific query coupling and error classification. |

For the first target's immediate Result, the current initialized reader
uses 9 and the batch targets 4 exchanges, but the batch can do more
local row processing before returning. A batch full of retained bodies
could target 5 exchanges in one coherent snapshot, but would require
combining retention reads with ordered failure handling for bodies that
wait never displays. Leave that work to `task read`. A persistent
projection or per-reader replay cache could avoid full history reloads
between groups. It adds lifecycle, memory and invalidation costs.
Revisit it only if rows or replay still dominate with batching. This
slice reads Team history once per group, including idle groups. Its
one-pass guarantee applies to consumed report pages, while full
authority replay still reads ledger Events.

## Decisions

### Use one bounded metadata read per group

Use the prepared wait reader. Version 1 accepts at most eight distinct
targets per group.
Request one page per target in cyclic CLI order, with a decimal sequence
position for each target and the existing server-side 50-report page limit. Check
the route, Team, fixed limit and prepared target scope before fetching.
Renewal reuses the original origin, actor, pane, session and placement
Event. Use the matching release on both sides. A missing batch capability produces an actionable version
failure. There is no new mixed-version fallback.

Use one storage-owned repeatable read snapshot for PostgreSQL, and the
existing SQLite read transaction. Recheck durable Worker registration
and load and validate the current Team history once. Reuse the
placement and report authorization checks. The authorization point is the
first registry read that establishes the snapshot. Revocation or seating
changes committed before it reject the affected read. Changes committed
after it affect the next read. No extra durable query is needed. Keep
SQL and transaction handles in storage. Build pages in one pass over report Events
above the applicable positions, excluding unrequested or unauthorized
targets. Return report metadata and a continuation indication only.
Cap the encoded batch at 1 MiB, below the unary transport budget. If needed
return an ordered prefix and leave the rest unvisited, with a typed
bounded-response failure if the first page cannot fit.

A request-wide transport, credential, placement, or storage failure
returns no observations. A per-Task refusal or invalid position stops
the authorized prefix and returns the first typed item failure in
visit order. No data for the refused target or suffix is included. Identify
the failed Task, include the consumed progress cursor and offer a wait for the
remaining targets with that cursor in the original wait mode.
Keep existing local binding verification and check the same live
Worker observation before disclosing the batch. Do not acquire the
writer fence for a batch read or hold a database snapshot across polls.

### Keep progress and transport positions separate

Feed the returned pages to the CLI consumer in cyclic target order.
Process rows in Event sequence order within each page. Stop at the
first qualifying report or item failure. Keep observed earlier rows,
and leave every unconsumed row and prefetched suffix unadvanced. A
batch observes one committed snapshot, so concurrent commits can become
visible on a later poll. It does not promise a global earliest Result.

For a fully consumed page, advance that Task's in-memory position
and preserve it across empty replies, timeout handling and verified
reader renewal. Read beyond that position on each subsequent visit.
Advance the public progress cursor only for consumed rows. On a new
invocation, a supplied cursor suppresses already-consumed Progress in
both wait modes, while stored Results always match.
It is not a transport high-water mark for a new invocation. An
unconsumed page can be fetched again after a failed transport or a
subsequent invocation. Terminal notices and JSON output remain as
documented.

### Keep the idle budget

Use the existing per-visit delay function, starting at 250 ms and
capped at five seconds divided by the number of distinct targets.
Account for each consumed visit as before. End each group at the sweep
boundary or the eight-target limit. Accumulate the delays for trailing idle
visits and sleep once at the end of a sweep. Keep polling immediate while
initial visits or continuations remain pending. Active visits reset the delay. This preserves the five-second idle sweep
budget excluding RPC time without sleeping between pages already
observed. Retain the original monotonic deadline and interrupt
handling around prepares, reads, retries and sleeps. Retry only
transient failures through the existing bounded path. Definitive
rejection and changed placement stop the wait.

## Verification and limits

Use deterministic cursors and a paused clock to compare page visits,
polling opportunities and sleep budget with the current singleton
flow. Include early Result, late Result, all-empty, hot/cold targets,
mid-page match and missed-response renewal. Check PostgreSQL query
counts on disposable infrastructure by instrumenting the actual
application boundary. Compare one and many Teams, and empty and
nonempty groups, separately from preparation. Count history rows in
addition to statements so repeated Event replay remains visible.
Before any new performance trial, record the fixtures, measurements
and acceptance criteria under the
[experiment contract](../../../../docs/experiments/README.md#shared-experiment-contract).
The estimates here are neither latency measurements nor benchmarks.
