+++
[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Limit cancellation notice discovery to matching Events"
status = "On hold"
reason = "Full-sweep scans dropped from about 65,000 ledger rows to at most 40 matching rows. Integration and migration rehearsal are pending."
revisit_when = "Run the same bound query on a representative Ledger. Before deployment, time the combined index build with writers stopped."

[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "diagnosis"
title = "Validate the cancellation index probe"
status = "Stopped"
reason = "Two probes stopped before valid comparison: direct index-name lookup missed the bitmap node and the next probe exposed a mismatch in the counted boundary."
revisit_when = "Repeat the same bound query with recursive plan inspection and separate matching and returned row counts."
anchor = "stopped-index-probes"
+++

# Limit cancellation notice discovery to matching Events

> Historical fixture source at `0f062f052`: [`docs/experiments/storage/fixtures/cancellation-notice-index`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/cancellation-notice-index).

The measured cancellation index was outside develop.

This is a plan and row-count comparison. End-to-end timing, paired A/A spread and maintenance duration: Not measured.

## Preregistration

Compare the query in [cancellation discovery](../../../packages/storage/src/ledger/cancellation.rs#L93)
on the replayed recovery branch, `478d6681`, with and without the new
partial index. Both halves include the deferred recovery index. Use the
exact SQL from the adapter, bind the Node and cursor, and keep the selected
columns, ascending sequence order, and page limit unchanged.

The primary metric is ledger rows visited by the query. A full cursor
sweep for a Node with no notices, three sparse notices, or 40 notices at
the tail must use the cancellation index and visit only the matching
rows returned. Verify the next page, an empty page at the end, and a
rewind against the same fixture. Compare generic and custom PostgreSQL
plans with normal planner settings. Stop on incorrect results or
unsupported scan instrumentation.

## Conditions

The [fixture](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/storage/fixtures/cancellation-notice-index/measure.ts) seeds 65,000
synthetic Events in each disposable database, with 3 sparse notices, 40
tail notices, and unrelated notices. Both phases use the same physical
rows and run `ANALYZE`. Each phase measures each cursor once. The
repeated first tail page gives a within-phase row-count control. Rows
visited are a structural metric. Wall time, write overhead, and WAL
volume are outside this trial. The shared Linux x86-64 runner used an
AMD Ryzen 9 9955HX, kernel 7.3.6, SQLite 3.54.1, and PostgreSQL 19.0.
CPU affinity and virtualization status are unverified. The final run
recorded load averages of 17.65, 14.63, and 10.24. Checks and measurement
used separate sequential payloads, each under one shared-runner slot.

Set `AZAMI_SCAN_TMP` to the private temporary SQLite directory and
`AZAMI_SQLITE_SCANSTATUS_LIB` to the SQLite library from this checkout's
locked `libsqlite3-sys` amalgamation, built with
`-DSQLITE_ENABLE_STMT_SCANSTATUS`. Initialize an empty
`cancellation_index` database on a private PostgreSQL 19 Unix socket
and set `AZAMI_TEST_POSTGRES_DISPOSABLE=1` and the standard `PG*`
connection variables. Run the fixture from the checkout root in a
single shared-runner slot:

```sh
bun run docs/experiments/storage/fixtures/cancellation-notice-index/measure.ts
```

SQLite reports `SQLITE_SCANSTAT_NVISIT` for the ledger loop and
`EXPLAIN QUERY PLAN`. PostgreSQL reports scan rows plus rows removed
by filter or index recheck in `EXPLAIN (ANALYZE, BUFFERS, TIMING OFF)`.
These counts describe visited ledger rows. The PostgreSQL plans also
report buffers.

## Results

The candidate is `e99a00fa`, stacked on the recovery branch replayed
onto `4620cdd2`. The 36 final observations cover two index conditions,
six cases, and three backend or plan modes. Values below are visited
ledger rows before and after the index.

| Plan mode | Empty Node | Sparse notices | First 32 at tail | Next page | After last notice | Rewind |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| SQLite | 65000 → 0 | 65000 → 3 | 64992 → 32 | 8 → 8 | 0 → 0 | 64992 → 32 |
| PostgreSQL generic | 65000 → 0 | 65000 → 3 | 64992 → 32 | 8 → 8 | 0 → 0 | 64992 → 32 |
| PostgreSQL custom | 65000 → 0 | 65000 → 3 | 65000 → 40 | 8 → 8 | 0 → 0 | 65000 → 40 |

SQLite searched the rowid primary key before the change. PostgreSQL
used the primary key in generic mode and a sequential scan for the
custom full-sweep cases. The new index is used on all full-sweep cases.
Custom PostgreSQL plans use a bitmap and sort for the first tail page.
They visit all 40 matching rows before returning 32. This exceeds the
preregistered 32-visit target for that case and excludes all nonmatching
rows. A rewind reproduced the original tail-page count within each
phase. The returned sequence lists were identical to the expected
ascending pages, with eight rows on the next page and zero at the end.

<a id="stopped-index-probes"></a>

The first probe stopped because it looked for the index name directly
on the heap scan. A second probe identified the bitmap index by walking
the plan and exposed the distinction between matching and returned
rows. The full rerun kept the normal planner settings and validated
the matching-row bound. Both stopped attempts are preserved.

### Evidence

The [sample journal](fixtures/cancellation-notice-index/samples.txt)
contains the plans and has SHA-256
`cb0cb23656765582ad41b7be65874dcb65a0c497b435b9163a2d353cade72b87`.
The measured fixture has SHA-256
`9bbf85fe7203367e24f16270d4c67be96e38901c7f269b4039cb891fe9caf3ed`.
The SQLite amalgamation has SHA-256
`0c657666d819f261cc4007526ad57e1669de9949df7a8ea847aa284a2bf0ee52`.

The unfiltered originals are restricted because they contain private
machine paths. Contact the maintainers with this record and a checksum
to request access.

| Restricted original | SHA-256 |
| --- | --- |
| Product verification and first probe stop | `095c4c4df189a94475c370f241f65f04f4be08b6e4da83ac4cd9160ebe9a643f` |
| Bitmap probe stop at the preregistered bound | `cbbb18842f1cd7c0d6a1343153c7cf0eac78bd9f0d0b5579d8536b47701cdfec` |
| Complete before-and-after plan comparison | `133e7fe45959b13b7067bdb856f0304aabc3eadcaf390b63b1974b787713867b` |

## Decision

The partial index removes the long scan of unrelated Events on the
one-second cancellation sweep and preserves the query and cursor. The
exact planner choice depends on Ledger statistics and backend. The
index shares the unreleased delivery recovery migration. The previously
applied baseline and authentication migration checksums remain intact.

## Revisit conditions

Repeat the bound query on a representative Ledger if a full sweep
again grows with unrelated Events, or if the planner chooses a broad
scan. Before deployment, rehearse the combined migration with writers
stopped to size the maintenance window. The writer overhead and duration
of building both indexes are unmeasured.

### Cleanup

The temporary PostgreSQL listeners stopped. The database directories,
compiled SQLite probe library, build target, and test worktree were
removed after preserving the originals and sample journal.
