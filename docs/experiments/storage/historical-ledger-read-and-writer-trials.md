+++
[[trials]]
date = "2026-12-22"
topic = "storage"
trial_kind = "diagnosis"
anchor = "fresh-only-sqlite-wal"
title = "Fresh-only SQLite WAL"
status = "Declined"
reason = "A current-schema rollback-journal Ledger was accepted and retained DELETE mode, leaving writer COMMIT exposed to SQLITE_BUSY."
revisit_when = "Revisit only if admission changes so that no accepted SQLite Ledger can retain rollback mode. Test fresh startup, explicit migrate, and a current-schema reopen."

[[trials]]
date = "2026-12-20"
topic = "storage"
trial_kind = "cpu"
anchor = "server-cpu-after-writer-reuse"
title = "Server CPU after writer reuse"
status = "On hold"
reason = "Repeated reads were a candidate for the next change. No read-path fix was timed in this trial."
revisit_when = "Repeat the same held Task and recovery workload with matched outcomes and capture CPU by entry point."

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
anchor = "explicit-recipient-on-a-cold-history"
title = "Explicit recipient on a cold history"
status = "Declined"
reason = "The historical borrowed-projection candidate was rejected for explicit recipients because a cache miss could add a second complete history read."
revisit_when = "Revisit if explicit-recipient reads can use the same verified projection even when the prepared snapshot is too large to retain."

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "latency"
anchor = "current-rows-and-open-task-projections"
title = "Current rows and open Task projections"
status = "On hold"
reason = "The projections reduced decoded history. PostgreSQL seat-read p95 missed its target and the draft open Task migration did not ship."
revisit_when = "Measure caller-specific current reads against the existing scoped read. Include projection write, backfill and rollback costs."

[[trials]]
date = "2026-12-23"
topic = "storage"
trial_kind = "diagnosis"
anchor = "writer-tail-under-pressure"
title = "Writer tail under pressure"
status = "On hold"
reason = "The controlled stalls distinguished callback pauses after acquisition from BEGIN waiting before acquisition. The original long holds were not attributed to either."
revisit_when = "Capture connection or callback wakeups and synchronized file I/O on the same naturally slow sample before changing the writer."

[[trials]]
date = "2026-12-21"
topic = "storage"
trial_kind = "memory"
anchor = "live-state-sizing-and-representation"
title = "Live state sizing and representation"
status = "On hold"
reason = "The survey estimated storage savings, but the deployed RSS remained unattributed. The memory-only stage was conditional and never tested."
revisit_when = "Measure indexed database reads first. Only test a resident view if the measured database work still misses the target."
+++

# Historical Ledger read and writer trials

The entries preserve observations from earlier revisions. Dates and revisions
refer to the original trials. No measurements were repeated for this record.

## Server CPU after writer reuse

The PostgreSQL fixture used Server revision `1fd1986e` and profiled held Task
waits and Delivery recovery after writer history reuse. The complete sample used
43.328 attributed CPU seconds of 45.448 total CPU seconds in the cold phase. The
teardown-failed sample used 40.367 in 42.368, and the repeat that hit a heartbeat
timeout used 49.791 in 51.632. Both failed runs exited 101 and remain separate.
The failed repeat recorded 27 foreground failures in its warm phase, versus zero
in the complete sample. The profile implicated repeated long-Team replay during
reads, including recovery, despite writer history reuse. Source records:
`b581141b0`, `a313d2105`, `33a043ca5`.

**Decision.** Repeated reads were a candidate for the next change. No read-path
fix was timed in this trial.

**Revisit.** Repeat the same held Task and recovery workload with matched
outcomes and capture CPU by entry point.

## Explicit recipient on a cold history

The real Prepare and Execute handlers ran on isolated in-memory SQLite on Apple
silicon with 46,538 Events, including 46,524 Message facts. The first seed had
different author and coordinator IDs and was rejected during replay. With
retained history, eight cold runs per arm gave p50 383.6 ms (seat rows) and 382.0
ms (borrowed projection). Sixteen warm samples per arm gave 4.7 and 5.9 ms.
Disabling snapshot publication changed full-history rows from 46,538 to 93,076
across the two arms. The one traced time per arm, 504.4 and 773.0 ms, is
illustrative. Source `e1d624ea2`;
[normalized extract](fixtures/member-list-explicit-cold.txt) SHA-256
`e67b8ee3e5e31069437f152dae014af3163de7c8d722c69995e38fa93bf96d48`.

**Decision.** The historical borrowed-projection candidate was rejected for
explicit recipients because a cache miss could add a second complete history
read.

**Revisit.** Revisit if explicit-recipient reads can use the same verified
projection even when the prepared snapshot is too large to retain.

## Current rows and open Task projections

The proposals at `4d93a3220` through `a53bd6d86` narrowed the initial view to a
Member listing their own open Tasks. They kept one authoritative replay and
called for comparing read savings against index writes. The historical
current-row, current-seat, and open Task prototype series is preserved at
`4fa0b51ce` through `de77f31fe`. On the PostgreSQL 1× fixture, current-seat
variants with and without a Task table read 228 SQL result rows versus 176,055,
but increased statement count from 26 to 89 and protocol exchanges from 48 to
111. In the SQLite Task-first timing fixture with 94,016 Events, two candidate
cohorts of 12 yielded p95 40.233 and 41.691 ms. Baseline cohorts ranged from
67.823 to 1,803.578 ms p95. The SQLite comparison preserved CLI output. The
baseline spread and the backend difference limit the claim.

**Decision.** The projections reduced decoded history. PostgreSQL seat-read p95
missed its target and the draft open Task migration did not ship.

**Revisit.** Measure caller-specific current reads against the existing scoped
read. Include projection write, backfill and rollback costs.

## Writer tail under pressure

This follow-up to [reader renewal](ledger-reader-renewal-writer.md) used
`56976958` and the Nextest CI profile. Real cancellations and renewals held the
writer for over a second in the instrumented run, while the zero-row scan also
had a separate delay. The forced commit callback spent 0.217 ms in activation and
1,002.365 ms waiting in its callback. The forced rollback spent 0.029 ms on
expiry UPDATE and 1,003.046 ms in its callback. The queued writer control spent
0.002 ms in handoff and 1,033.069 ms in BEGIN before acquiring the writer. The
separately observed file-I/O stalls over 100 ms lacked a causal link to these
holds. Source `540028f92` and `aee432986` contain the original probe notes. The
pressure log with the connection-thread probe has SHA-256
`e68f850a94cfccdd7a96aad0f4a30eb501a9e5cebe5e28c57e78cc07befb5fbf`. The earlier
default and pressure runs have SHA-256
`4842edbbf2011a99dc0dcb99e1241b5ba13904cc2ebf0c03191de511da377f3b` and
`6a9ae75e48194b7f88b25004944a432b44f6474b6bdc74d21d4cb69ee82402a1`.

**Decision.** The controlled stalls distinguished callback pauses after
acquisition from BEGIN waiting before acquisition. The original long holds were
not attributed to either.

**Revisit.** Capture connection or callback wakeups and synchronized file I/O on
the same naturally slow sample before changing the writer.

## Live state sizing and representation

The representation survey at `2f7694a2b` and `da77f06d5` saw about
502 MiB of deployment RSS flat for four minutes. It did not identify
the owners. The separate 79,982-Message fixture estimated 51–54 MiB
for a compact Message layout and 1.53 MiB of repeated string bytes.
These estimates are not process-memory measurements. The
[measured slot trial](ledger-event-slot-real-mix.md) covers the smaller
change to boxed Start facts.

The design at `26c6b3888` through `5bf40cde2` proposed qualifying a
request-local indexed Task read first. Retire history materialization
one reader or writer at a time and drop each Team's view after committed
end. The estimated database-backed work through stage two was 390–700
production lines added and 485–750 removed, before a possible Task
projection. The memory-only stage was conditional on a demonstrated
SQL bottleneck and leadership ownership of the same Ledger. Compare
end, rollback and lost-COMMIT behavior, as well as memory and latency,
before any adoption decision.

**Decision.** The survey estimated storage savings, but the deployed RSS
remained unattributed. The memory-only stage was conditional and never
tested.

**Revisit.** Measure indexed database reads first. Only test a resident
view if the measured database work still misses the target.

## Fresh-only SQLite WAL

A Linux prototype on `e84a4a5b` restricted WAL configuration to empty
Ledgers. Fresh explicit migration and startup both set WAL. A current
schema created with the matching migration history, then put in DELETE
mode, was accepted and stayed in DELETE mode on startup. A live reader
then made an overlapping writer fail at COMMIT with SQLite code 5
(`SQLITE_BUSY`). The targeted matrix passed its one expected-outcome
test. The Server correctness run passed 155 tests, with 28 ignored.
Both exited 0. No latency comparison was measured.

**Decision.** Decline the fresh-only prototype. The accepted current
schema can still use rollback journaling. Keep the bounded transition
at Ledger admission from `e84a4a5b`. This trial is independent of the
[older synchronous-mode comparison](../decisions/sqlite-wal-full.md).

The original matrix log has SHA-256
`a4f3498d7dac376f6f84c5dba0ce7957231bdbeef2adfaf0a040fd279f084929`.
The maintainers can locate the restricted original using the digest.

## Original evidence

These are SHA-256 values of selected original files. The originals are
retained separately from this public record. For authorized access, contact
the maintainers with the record and digest.

| Original | SHA-256 |
| --- | --- |
| CPU baseline | `c016de30a6a21b89fe962ebb0bd4064c76415cee4245b3cb584cf6ffd095ddf9` |
| CPU teardown stop | `cf98ce52f3901bc0492d182abdab2328df31317a4360a3085500bb5251bd1a33` |
| CPU heartbeat stop | `5d43b435756cbf0798713f679c9b39f593fe493d81694eddcd3f813cec108368` |
| PostgreSQL current-row probe | `355c8f65210e640f8548f9bee974d2f32673f79f0422b5cdf1253fa7cfff52c1` |
| SQLite open Task read | `b4af1a6e8fad4610a9133e72aed7c13503960c5cebb497a5e938216bc0f328cd` |
