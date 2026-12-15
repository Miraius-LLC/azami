+++
[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Compare PostgreSQL 19 TOAST codecs on ordered Ledger reads"
status = "Declined"
reason = "The bundled LZ4 default cut warm synthetic history execution from 28.745 to 17.547 ms. Keep the upstream default without adding a codec override or rewriting stored Events."
revisit_when = "Repeat paired ordered reads with a sanitized production-shaped distribution on both codecs if residual Team history execution exceeds 10 ms after reuse and large Events are common. Use the same 15% regression gate and A/A spread check."
anchor = "ordered-history"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "latency"
title = "Open the first PostgreSQL 19 codec fixture"
status = "Stopped"
reason = "The bundled psql failed to resolve a libpq symbol before any samples were taken."
revisit_when = "Repeat the same fixture with a working psql 19 client and keep the server binary fixed. Require a successful settings query before timing."
anchor = "first-attempt"

[[trials]]
date = "2026-12-16"
topic = "storage"
trial_kind = "diagnosis"
title = "Verify PostgreSQL 19 advisory lock counters"
status = "Adopted"
reason = "The cumulative counter recorded the successful long wait but excluded the timed-out contender. Use it with pg_locks and Azami traces during diagnosis."
anchor = "lock-observation"
+++

# PostgreSQL 19 TOAST compression on ordered Ledger reads

## Preregistration

**Question.** Does PostgreSQL 19's LZ4 default change the cost of loading a
Team history with mixed inline and compressible out-of-line Event payloads?
Keep the default unless replay output differs or paired server time regresses
by at least 15% and by more than the worst A/A relative difference. A saving
below 1 ms per 5,000 Events is insufficient to justify a product-side codec
override. This is a deliberately TOAST-heavy synthetic bound, with no
production payload distribution available.

**Versions and conditions.** Azami baseline and candidate both use
`ec282484`. The treatment is the session default codec while inserting
into fresh copies of the same Ledger schema. Run a PostgreSQL 19.0 native
binary with a private socket, fixed 128 MiB shared buffers, default durability,
one reader and no parallel query workers. Capture the binary SHA-256, OS
and CPU architecture, CPU count, one-minute load and relevant settings.
This is a warm cache comparison. No cold-cache, WAL-throughput, TLS,
network, SQLx, JSON decoding, domain replay or CLI latency claim follows.

**Fixture and entry.** Invoke
`sh docs/experiments/storage/fixtures/postgresql-19-fit/run.sh POSTGRES_BIN OUTPUT_DIR`
from the repository root. Use PostgreSQL migration 0003 and the projection,
range bounds and ordering from `packages/storage/src/ledger.rs:4207–4213`.
Insert 40,000 Events across eight interleaved Teams with deterministic short
and long text. Read all 5,000 Events for a fixed Team. Compare full ordered
row hashes outside the timer. Query timing is PostgreSQL's
`EXPLAIN (ANALYZE, BUFFERS, TIMING OFF, SERIALIZE TEXT, FORMAT JSON)`
execution time. Preserve per-run plan, shared hits/reads, table bytes and
sample time. Count detected checksums and run a separate `amcheck` smoke
on the intact fixture after timing.

**Sampling.** Warm each of pglz A1, independent pglz A2 and lz4 B twice.
Take eight A1/A2 pairs, then eight A1/B pairs, reversing the order each
pair. Run one query at a time on a private cluster. Stop if the executable
is unavailable, codecs cannot be established, row hashes differ, or a SQL
operation fails. Preserve original outputs and report any incomplete run.

### Advisory lock observation

On the same PostgreSQL binary, start a fresh private cluster with the
same harness and a third argument `lock`. This is a capability check,
with one matched control and observation per condition, not a latency
benchmark. Hold the same two-integer transaction advisory lock as
`packages/storage/src/postgres.rs:293–299`. Detect the queued contender
with `pg_locks` and `pg_blocking_pids` from a third connection before
releasing the holder. The successful contender waits at least one second
with its local `deadlock_timeout` at 200 ms. Expect the cluster's
`pg_stat_lock` advisory wait delta to be one. The control contender uses
`lock_timeout=100ms` with the lock still held. Expect SQLSTATE 55P03 and no
increment. Stop on unexpected status or absence of a queued contender.

## Conditions

PostgreSQL 19.0, native arm64 Darwin 27.3.0, 18 logical CPUs, private
Unix socket, and 128 MiB shared buffers. The account-wide check queue
admitted each run separately. The one-minute host load at startup was
35.76 for history timing and 34.77 for lock observation. The host also ran
uncontrolled background work. The experiment does not bound performance on quieter
machines. There was one history client at a time, with default durability,
no parallel query nodes and zero recorded shared buffer reads across the
warm samples. The lock smoke used only the holder, contender and short
observer queries. Its functional result is independent of the absolute
wait time.

The [fixture](fixtures/postgresql-19-fit/) retains the SQL, shell,
settings, original sample outputs and [SHA-256 manifest](fixtures/postgresql-19-fit/SHA256SUMS).
The server binary digest and operating conditions are in the
[timing environment](fixtures/postgresql-19-fit/evidence/environment.txt)
and [lock environment](fixtures/postgresql-19-fit/lock-evidence/environment.txt).
Azami source and query are pinned to `ec282484`. A separately installed
psql 19.0 was provided through `PSQL`
after the initial client failure. No data from a regular Ledger was used.

## Results

### First attempt

The first cluster started and stopped cleanly. The bundled psql exited
134 when its dynamic loader could not resolve `PQbackendPID`. Timing was
never entered. [Stopped attempt](fixtures/postgresql-19-fit/stopped-client/outcome.txt)

### Ordered history

Each copy contained 40,000 Events and 20,000 out-of-line values of its
intended codec. All three ordered 5,000-row outputs had the same hash.
Both timing cohorts completed all eight pairs, with no exclusions.
Recorded total relation size includes indexes and TOAST. Each plan
used a bitmap heap scan and in-memory sort. PostgreSQL counted 782
shared hits in the query plan and 7,523 more in text serialization.
Text output was 27,177 KiB, deliberately large. `TIMING OFF` omits
separate serialization time. Overall execution time includes the
serialization work. [EXPLAIN manual](https://www.postgresql.org/docs/19/sql-explain.html)

| Cohort | Pairs | Baseline median (range), ms | Comparison median (range), ms |
| --- | ---: | ---: | ---: |
| A/A, two pglz copies | 8/8 | 27.623 (26.286–30.314) | 27.548 (26.241–28.762) |
| A/B, pglz and lz4 | 8/8 | 28.745 (26.492–30.136) | 17.547 (16.351–19.113) |

Paired relative changes were −11.0% to +4.9% for A/A and −45.7% to
−33.7% for A/B. Total relation bytes were 177,577,984 for pglz and
136,151,040 for lz4 (23.3% smaller). The positive structural check
returned zero heap or TOAST issues and the B-tree check succeeded.
No damaged pages were injected. The observations quantify one
synthetic payload and are machine- and data-dependent.
[Timing samples](fixtures/postgresql-19-fit/evidence/timings.csv) ·
[Plan records](fixtures/postgresql-19-fit/evidence/plans.jsonl) ·
[Row hashes](fixtures/postgresql-19-fit/evidence/row-hashes.csv) ·
[Integrity result](fixtures/postgresql-19-fit/evidence/integrity.json)

### Lock observation

The shared advisory counter started at 0. The timed-out contender
returned 55P03 and left it at 0. The observer saw one pending advisory
request and one blocker before releasing the holder. The successful
contender incremented the counter to 1 with a cumulative wait of
1,180.94 ms in this run. This was one control and one observation
with no exclusions. Treat the elapsed time as a fixture check rather
than a production statistic.
[Counters](fixtures/postgresql-19-fit/lock-evidence/lock.csv) ·
[Outcomes](fixtures/postgresql-19-fit/lock-evidence/lock-outcome.txt) ·
[PostgreSQL statistics](https://www.postgresql.org/docs/19/monitoring-stats.html#MONITORING-PG-STAT-LOCK-VIEW)

The three disposable clusters stopped, their private sockets were
verified absent, and the scratch data was removed. Only the tracked
fixture and evidence remain.

## Decision

Keep the upstream codec and avoid a product override or mass rewrite.
The measured effect clears variance in the synthetic case where
large values are compressed. It does not establish how often that case
occurs in real Teams, or how much CLI time it contributes. The
larger existing wins came from avoiding transfers and replay.
Use the advisory counter together with live blockers and command spans
for diagnosis. The counter alone undercounts lock contention.
[Azami fit audit](../../research/postgresql-19-fit.md)

## Revisit conditions

If residual slow reads repeatedly spend more than 10 ms in the server
history query after replay reuse, repeat the paired range test with the
same query, a sanitized production-shaped Event size distribution and
the same 15% threshold beyond A/A variation. Reopen lock instrumentation
only if per-command spans show substantial time missing from cluster
counters and the existing live blocker sampling cannot explain it.
