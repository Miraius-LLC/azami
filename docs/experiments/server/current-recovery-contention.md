+++
[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Separate reoffer discovery from other recovery offers"
status = "Declined"
reason = "The cold read exceeded 20 ms, but the lead declined scheduling separation. Ordinary delivery uses another path, and the measured delay does not yet justify roughly 50 added lines of concurrency in recovery."
revisit_when = "Reopen when cancellation or deadline processing on a real Ledger waits at least 100 ms behind this read."
anchor = "scheduling"

[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Index the current cancellation discovery query"
status = "Declined"
reason = "At 65,000 Events PostgreSQL 19 discovery p95 improved from 4.700 to 0.226 ms, below the threshold that justifies adding migration policy and write overhead."
revisit_when = "Reopen if the same cancellation discovery query exceeds 20 ms p95 on a representative Ledger. Recheck write overhead and rehearse an additive migration."
anchor = "index"

[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "diagnosis"
title = "Start a local PostgreSQL cancellation-index cohort"
status = "Stopped"
reason = "Client tooling lacked the PostgreSQL server executable. No sample was collected, and the paired PostgreSQL cohort ran on a different Linux host."
revisit_when = "Use a complete local PostgreSQL 19 distribution and repeat the exact fixture if a macOS PostgreSQL result is needed."
anchor = "stopped"

[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Measure unpaused reoffer history on PostgreSQL 19"
status = "Declined"
reason = "The cold read exceeded 20 ms but the lead declined scheduling separation after the query-plan correction. Ordinary delivery uses another path."
revisit_when = "Reopen when cancellation or deadline processing on a real Ledger waits at least 100 ms behind this read."
anchor = "unpaused-reoffer"
[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Diagnose the PostgreSQL reoffer query plan switch"
status = "Adopted"
reason = "ANALYZE did not prevent a sixth-execution generic plan with 646 repeated ended checks. Distinct candidate Team IDs reduce it to one, with no new index or setting."
revisit_when = "If the same query regresses on a representative Ledger, check the number of ended probes and the custom and generic plans again."
anchor = "reoffer-plan"

[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "diagnosis"
title = "Check related PostgreSQL statements for generic-plan regressions"
status = "Declined"
reason = "None of the 15 statement variants met both the fivefold and 20 ms slowdown thresholds. The enrolled directory was slow in both modes and did not qualify for the same rewrite."
revisit_when = "Measure the enrolled directory separately if its latency is observed in normal Node-scoped reads."
anchor = "related-plans"

[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Resolve Node directory Team starts once"
status = "Adopted"
reason = "On the analyzed copy, the median for the enrolled Team directory fell from 1,798.360 to 0.312 ms. The separate local Node inventory and revocation queries fell from about 9 ms to about 1 ms."
revisit_when = "Repeat the three SQL probes on a representative Ledger if directory reads or revocation again hold up requests."
anchor = "node-directory"


+++

# Recovery contention and cancellation discovery

> Historical fixture source at `0f062f052`: [`docs/experiments/server/fixtures/current-recovery-contention`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/current-recovery-contention).

## Preregistration

Use `8c113febf` for both comparisons. The historical inputs are
`7f26ceef6`, `8df161dd6`, and `e99a00fa9`. Reuse the current recovery
entry point rather than porting the old Ledger migrations or the entire
candidate. See the [prior Message trial](quick-message-delivery.md) and
[prior cancellation index trial](../storage/cancellation-notice-index.md).

| Cohort | Held fixed | Change and primary metrics | Decision criterion |
| --- | --- | --- | --- |
| Scheduling | Same durable Task cancellation and replacement Worker with Task recovery enabled. Insert one 75 ms readiness pause before the first reoffer read. | Compare inline scan to one independent scan per recovery stream. Time request for the next recovery offer to validated cancellation offer. Record whether the reoffer pause was still in effect. | Require matching IDs, payloads and existing assertions, plus at least 50 ms p95 recovery of the injected delay beyond A/A. This proves scheduling only, not prevalence of the delay in production. |
| Index | Same current baseline schema, exact cancellation query and arguments, 65,000 Events with 40 matching notices at the tail, warm read cache. | Compare no index to the original partial index. Report discovery query p50, p95, p99, and spread. Also time homogeneous batches of unrelated and cancellation registrations, and count extra index bytes and entries. | Require identical ordered rows and a changed plan. Prefer the index only if the discovery gain exceeds A/A and the maintenance cost matches the sparse predicate. |

Run cohorts sequentially on one developer macOS host. Scheduling uses the
unoptimized test binary, a private SQLite fixture, and 2 warm-up, 8 A/A
and 16 A/B pairs. Alternate A/B and B/A. For the short query use 2 warm-ups,
8 A/A and 16 A/B pairs, with 16 identical queries per sample and time
divided by 16. Run the write cost comparison with 1,000 appended rows
per batch, roll back each batch, and use the same pair counts. Verify row
order before timing. Stop on an invalid offer or mismatched rows. The
combined measurement budget is about one minute, excluding builds and
fixture setup. Tail values in these samples are descriptive.

## Conditions

Baseline inspection targets
`apps/server/src/workers/registry.rs:2659` and
`packages/storage/src/ledger/cancellation.rs:108`.
The normal subscription and recovery stream are selected separately at
`apps/server/src/workers.rs:343`. Neither probe measures agent input or
ordinary direct Message latency.

The scheduling fixture uses the existing cancellation recovery test and
validates notice ID, action, purpose, target and body before counting a
sample. The test-only arm selector runs both variants in the same binary.
Its SHA-256 is
`945663876573b1f10fa17291ce4d8030328c48c674af7e708a60dfd400d369e4`.
The separate scan keeps a single owned background read per stream. The
75 ms gate is artificial and starts before touching the Ledger.

The index fixture loads the current baseline schema before inserting
synthetic Events. SQLite uses two memory databases. PostgreSQL uses two
disposable loopback databases on the same local cluster. Rows have the
same Node, with the requested notice rows at the end. Write batches
deliberately use both all-unrelated and all-matching registrations as
bounds. Write timings include rollback; PostgreSQL WAL includes both the
batch and rollback. No provider, live Worker, or operational Ledger is used.

| Host | Conditions |
| --- | --- |
| macOS developer host | Apple M5 Pro, 18 logical CPUs, macOS 27.3, Rust 1.100.1, SQLite 3.54.0 for the Bun 1.5.0 index probe. One-minute load was 2.06 before scheduling and 2.51 after the local cohorts. No other build was observed in the process inventory before sampling. CPU utilization and affinity were not measured. |
| Linux shared test runner | x86-64, AMD Ryzen 9 9955HX, 32 logical CPUs, PostgreSQL 19.0, Bun 1.5.0. Load was 1.59 before and 1.62 after. The dedicated runner slot acquired immediately and completed in four seconds. CPU affinity and virtualization were unverified. |

Use the [reoffer overlay](fixtures/current-recovery-contention/reoffer-probe.patch)
only in a disposable checkout. Build once and pass the resulting Server
unit-test executable to the scheduling sampler. The environment switch
is test-only. For PostgreSQL set `PG19_BIN` to the binaries from a
complete PostgreSQL 19 installation on the test host.

```sh
fixture=docs/experiments/server/fixtures/current-recovery-contention
git apply "$fixture/reoffer-probe.patch"
cargo test --locked -p azami-server --lib --no-run
ruby "$fixture/measure-scheduling.rb" "$test_binary"
bun run "$fixture/measure-index.ts"
sh "$fixture/run-postgres.sh"
```

## Results

All scheduled samples completed. Each arm has 16 A/B samples, each
A/A has eight pairs, and warm-ups are excluded. The scheduling cohort
took 3.89 s and the SQLite index cohort took 2.64 s end to end. The
PostgreSQL slot time includes cluster startup and shutdown. Quantiles use
nearest rank for p95 and p99 and the median for p50. With 16 samples p95
and p99 equal the maximum. The reported A/A gap is the maximum absolute
difference within a pair.

<a id="scheduling"></a>

### Reoffer discovery and cancellation

| Arm | p50 / p95 / p99 (ms) | Min–max (ms) | Offers during the pause |
| --- | ---: | ---: | ---: |
| A/A inline | 79.002 / 79.290 / 79.290 | 78.194–79.290 | 0 / 16 |
| A/B inline | 79.317 / 79.754 / 79.754 | 77.838–79.754 | 0 / 16 |
| A/B independent | 0.672 / 0.785 / 0.785 | 0.575–0.785 | 16 / 16 |

The maximum A/A gap was 0.835 ms. The A/B p95 reduction was 78.969 ms.
Both arms preserved the original assertions for Delivery ID, target,
action, body, purpose and recorded reservation. Four existing scoped
tests passed on the prototype, covering the Message wake deadline,
deferred capacity, reoffer ordering on reconnect, and cancellation
discovery. A shakedown ran before collection and is excluded
(A 81.747 ms, B 0.758 ms).

This is a demonstrated scheduling dependency under a deliberately
blocked reoffer read. The Ledger was free during the pause. A stalled
database pool or writer can still delay both lanes. This does not
measure the frequency or duration of production stalls, input into an
agent, or a due Task's timing.

<a id="index"></a>

### Partial cancellation index

The exact query returned the same 32 ascending sequence IDs in every
arm. SQLite changed from a rowid range with predicate rechecks to the
partial index. The observed PostgreSQL plan changed from sequential
scan plus sort to an ordered index scan. PostgreSQL timings include
local client round trips to the private cluster.

| Backend and unit of work | A p50 / p95 / p99 (ms) | B p50 / p95 / p99 (ms) | A/B min–max (ms) | Maximum A/A gap (ms) |
| --- | ---: | ---: | ---: | ---: |
| SQLite discovery query | 2.3992 / 2.4404 / 2.4404 | 0.0037 / 0.0046 / 0.0046 | 2.3301–2.4404 / 0.0031–0.0046 | 0.0648 |
| PostgreSQL 19 discovery query | 4.4130 / 4.7002 / 4.7002 | 0.1164 / 0.2264 / 0.2264 | 4.2709–4.7002 / 0.0980–0.2264 | 0.3977 |
| SQLite 1,000 unrelated appends | 3.7385 / 4.3837 / 4.3837 | 3.7904 / 4.2227 / 4.2227 | 3.4680–4.3837 / 3.5406–4.2227 | 0.3802 |
| SQLite 1,000 notice appends | 3.7782 / 4.0443 / 4.0443 | 3.8839 / 4.6718 / 4.6718 | 3.6403–4.0443 / 3.6141–4.6718 | 0.3778 |
| PostgreSQL 19 1,000 unrelated appends | 3.3143 / 9.5550 / 9.5550 | 3.3786 / 3.6456 / 3.6456 | 3.2253–9.5550 / 3.2373–3.6456 | 0.2401 |
| PostgreSQL 19 1,000 notice appends | 3.4174 / 4.5945 / 4.5945 | 4.1683 / 4.6513 / 4.6513 | 3.3245–4.5945 / 3.9994–4.6513 | 0.7243 |

The unrelated write median differences were below A/A variation. Keep
the 9.555 ms PostgreSQL baseline outlier in the reported range. It does
not demonstrate a tail improvement for unrelated writes. For notices,
the index adds one entry per matching Event. The PostgreSQL median WAL
increase was 84,684 bytes per 1,000 notice writes (400,000 to 484,680
bytes, rounded). The unrelated write increase was 248 bytes per batch
against a maximum A/A gap of 2,520 bytes. The index occupied 4,096 bytes
on SQLite and 16,384 bytes on PostgreSQL with 40 indexed Events.
These batches roll back. They do not measure durable commit latency,
migration lock time, or replay after cancellation candidates are found.

<a id="stopped"></a>

### Stopped local PostgreSQL attempt

The macOS PostgreSQL client distribution included `initdb` but no
`postgres`. Startup failed before any data was created or any sample was
recorded. The first Linux launch also stopped before starting PostgreSQL
because the CPU inventory command matched English fields under a
different locale. The measured Linux run used a complete PostgreSQL
19 distribution and the C locale for that inventory. Both stops remain
separate from the reported sample counts.

### Originals

| Artifact | SHA-256 |
| --- | --- |
| [Scheduling samples](fixtures/current-recovery-contention/scheduling.tsv) | `080b854762959b97a8b3492a98a731e78b541503755bfaff03bad3662eefbde9` |
| [SQLite index samples and plans](fixtures/current-recovery-contention/sqlite.jsonl) | `258b589c9fe292ee113276c1266f81c307f319e92a63b4b122ca83675088f5ac` |
| [PostgreSQL index samples and plans](fixtures/current-recovery-contention/postgres.jsonl) | `4cdfc2880c983d915e334b83fb2802bac749359b3506f75e00a741f77487636f` |
| [Scheduling sampler](fixtures/current-recovery-contention/measure-scheduling.rb) | `9bddbf7020ef6981c897c8c35b2cec2c5b9b02abbfe61d3c5ffe25d55732c9ec` |
| [Scheduling overlay](fixtures/current-recovery-contention/reoffer-probe.patch) | `2353b215e3ec6a5d104e1659f6e71cd692fda06bac1e0d2408f1c92e0130305d` |
| [Index sampler](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/current-recovery-contention/measure-index.ts) | `cd3c502b0036b3b06d88ea75b2282d7afbcd5a93c9e0e919eef00511dff2aa9e` |
| [Disposable cluster runner](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/current-recovery-contention/run-postgres.sh) | `71b9ae1d3e1c47f54ef46c4308ad694e20dd753fe8d952026b7a81fa4e9220bf` |

## Decision

Recommend the independent scan as a narrow Server change. Keep one
owned background read per recovery stream and abort it when the stream
closes. Merge its cursor, skipped Teams and candidates when it finishes.
Let cancellation and due recovery checks proceed while it waits.
Retain the existing admission checks, per-window ordering and
publication fences. The measured overlay includes 79 additions and
30 deletions in the registry, including the A/B switch and pause
instrumentation. Removing the probe puts the implementation at about
50 additions and 25–30 deletions in the registry, plus targeted tests.
The broader deferred discovery and schema changes in `7f26ceef6`
were outside the measured comparison.

Decline the cancellation index. The savings at 65,000 Events do not
justify an additive migration and the extra work on matching writes.
The index takes three SQL lines per backend, but the current release
validator expects one frozen migration in
`packages/storage/src/compatibility.rs:34`. An additive implementation
must retain the recorded checksum of `0001`. Neither migration time
nor durable mixed-workload commit cost was measured.

The scheduling invariant is independent of machine speed, but the
measurements and query plans depend on the workload, platform and
database statistics.

## Revisit conditions

Before integrating the Server change, repeat the scheduling fixture and
require correct ordering when an earlier Task shares the destination.
Also cover generation replacement during the read and failure of the
background read. Use a representative measured reoffer overlap if
estimating production latency.

Reopen the index only when the same discovery query exceeds 20 ms p95
on a representative Ledger. Then build it on a disposable retained Ledger
with the writers stopped. Confirm identical pages at cursor zero,
between notices and after the last notice, and report build duration and
durable mixed-workload commit cost.

### Cleanup

The scheduling fixture closed its temporary SQLite databases. The
PostgreSQL fixture stopped its listener, removed the disposable cluster,
and retained its initialization and shutdown logs outside the repository.
The documented byte digests cover the publishable originals. The Server
prototype was restored after preserving the overlay.

<a id="unpaused-reoffer"></a>

## Unpaused PostgreSQL 19 read

### Preregistration

Call the same `Storage::pending_delivery_reoffers` as the recovery stream
on `8c113febf` in an optimized build. Use a private restored Ledger copy
of roughly 3,800 Events and two 65,000-Event synthetic layouts. The
first puts roughly 1,000 Events in the eligible Team and the rest in an
unrelated Team. The second puts all 65,000 in one eligible Team, an
explicit upper-stress layout. On the restored copy, choose the Node
whose eligible active Teams have the most total Event rows. Emit only
aggregate counts and timestamps. Never emit Ledger contents, paths,
credentials, identifiers, or candidate payloads.

Measure the first scan at cursor zero with an empty Server history cache
and a warmed database connection. Also measure cursor zero with the
same cached history, then a no-change poll at the returned watermark.
Keep PostgreSQL and OS page caches warm and leave the fixture idle.
Use two warm-up rounds and 20 measured rounds per layout. Rotate the
layout order each round and retain first-half and second-half results
as same-condition controls. Report median, nearest-rank p95, and
maximum. Bound the measurement process to one minute after fixture
preparation. Stop on an unreadable Team or inconsistent results.

A synthetic 65,000-Event cold first scan at or above 20 ms p95 advances
the smallest scheduling proposal. If both layouts are below 20 ms p95,
decline the split and revisit on a representative read of at least
20 ms p95. Independently decline the cancellation index. Revisit its
exact discovery query after a representative p95 above 20 ms and
compare write and migration costs again.

### Reproduction

Use the [test-only probe](fixtures/current-recovery-contention/unpaused-probe.rs)
in a disposable checkout of the baseline. The restored database must
have default read-only transactions. Initialize two separate empty
databases for the synthetic layouts. Supply their loopback connection
URLs in the three fixture variables read by the probe. Keep the backup
and connection values outside the repository.

```sh
cat "$probe" >> packages/storage/src/ledger/delivery_scan_tests.rs
cargo test --locked --release -p azami-storage --lib --features test-fixtures --no-run
timeout 60s "$test_binary" --exact ledger::delivery_scan_tests::measure_unpaused_postgres_reoffers --ignored --nocapture
```

Run the build before reserving the measurement slot. The sample file
includes only aggregate timing and counts, and excludes the private
restoration and test diagnostics.

### Conditions and results

PostgreSQL 19.0 on an x86-64 Linux shared test runner, AMD Ryzen 9
9955HX, 32 logical CPUs. One-minute system load was 4.65 before
measurement and 4.49 after. The runner slot acquired immediately.
The release-profile test executable used Rust 1.100.1 and SHA-256
`1190363d081d44b358babbc5707eb035631ee453325e952e22d26fab918dfc46`.
We restored the snapshot to a private read-only database. One Node
and one active Team qualified, accounting for all 3,753 Event rows.
The test ran the current read-only storage function against a local
PostgreSQL connection with no artificial wait or concurrent writer.
No production process or Ledger was contacted.

All nine cases completed 20 samples after two warm-ups, for 180 timed
observations. Sampling took 12.037 s. The slot finished in 13 s,
including synthetic fixture setup. Connection setup and restore time
were outside the scan timers. Preparation attempts stopped on a tool
shim requiring trust and on a malformed string literal in the
test-only fixture. Neither produced timing samples.

| Ledger | Scan mode | p50 (ms) | p95 (ms) | Max (ms) | Min (ms) |
| --- | --- | ---: | ---: | ---: | ---: |
| Restored, 3,753 Events | Cold cursor zero | 276.037 | 284.823 | 288.585 | 13.173 |
| Restored, 3,753 Events | Cached cursor zero | 263.485 | 270.913 | 271.381 | 1.696 |
| Restored, 3,753 Events | Unchanged watermark | 0.427 | 0.498 | 0.514 | 0.274 |
| Synthetic, 65,000 Events spread across Teams | Cold cursor zero | 12.126 | 13.380 | 16.271 | 10.285 |
| Synthetic, 65,000 Events spread across Teams | Cached cursor zero | 8.800 | 9.642 | 12.285 | 8.068 |
| Synthetic, 65,000 Events spread across Teams | Unchanged watermark | 0.328 | 0.455 | 0.775 | 0.247 |
| Synthetic, 65,000 Events in one Team | Cold cursor zero | 81.743 | 87.437 | 88.282 | 75.425 |
| Synthetic, 65,000 Events in one Team | Cached cursor zero | 9.649 | 10.182 | 10.348 | 7.893 |
| Synthetic, 65,000 Events in one Team | Unchanged watermark | 0.352 | 0.487 | 0.510 | 0.303 |

Cold scans replayed exactly 3,753, 1,000 and 65,000 rows respectively.
Cached and unchanged scans performed zero cold replays. All scans
returned zero reoffer candidates and skipped no Team. The first and
second ten cold samples had p95 of 280.920 and 288.585 ms on the
restored copy, 12.799 and 16.271 ms on the spread layout, and 88.282
and 87.437 ms on the concentrated layout. With ten samples p95 is
the maximum.

The restored copy showed a step change from roughly 13–17 ms on the
early cold calls to roughly 269–289 ms later. Its cached calls showed
the same shift without a history replay. A prepared-plan change is
one possible cause. The trial did not collect per-statement timings
or private query plans, so it does not assign the difference to
history decoding or database planning. Repeating cursor zero is a
controlled diagnostic. These timings estimate how long a concurrent
recovery offer could have to wait behind that scan. They do not give
the fraction of production offers that overlap it or the time to
reach an agent.

### Decision and revisit conditions

The original timings reached the one-scan proposal threshold. The concentrated synthetic
layout crossed the 20 ms threshold, and the restored copy did so at
its current size. The spread layout and unchanged polls stayed below
the threshold. The proposed design used one abortable reoffer read per recovery
stream, merging its cursor, skipped Teams and candidates on completion,
and keeping cancellation and due recovery checks able to advance on
other destinations. Preserve generation checks, per-window ordering,
and publication fences. Estimate roughly 50 added and 25–30 removed
registry lines plus focused tests from the measured overlay.
The plan correction and final scheduling decision are recorded below.

The cancellation index remains declined. Reopen it if the exact
cancellation discovery query exceeds 20 ms p95 on a representative
Ledger, then compare durable writes and migration time again.

| Original | SHA-256 |
| --- | --- |
| [Aggregate samples](fixtures/current-recovery-contention/unpaused-samples.txt) | `a9d4fc52124d5e50b53dd60385d49534070382507fec6de4c02e685d1a017e47` |
| [Test-only timing probe](fixtures/current-recovery-contention/unpaused-probe.rs) | `2b7306fb0883d8a3281fd7c6d5467f786a87ce01a10edfd82bd4d83c359a2ad9` |

The temporary PostgreSQL listener was stopped and its database
directory, transferred backup, and connection settings were removed.
The original backup stayed in its original private location. The
journal contains only timings and aggregate counts.

<a id="reoffer-plan"></a>

## PostgreSQL prepared reoffer plan

### Preregistration

Keep the scheduling change on hold. On the same private restored copy,
run `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON)` on the exact recovery
watermark and Team-discovery statements from
`packages/storage/src/ledger.rs:2542`. Before and after explicit
`ANALYZE`, run each statement 15 times on a fresh prepared statement
in each of auto, forced custom and forced generic modes. Record
the first execution where the plan changes, counters from
`pg_prepared_statements`, and only numerical and structural plan
information. Exclude filters and all data-bearing plan fields.

If the difference remains after `ANALYZE`, compare the original with
two SQL-only candidates: deduplicate candidate Team IDs before
checking for ended Teams, and the existing non-null anti-membership
pattern from the directory reader. Check identical ordered output
at cursor zero, a middle cursor, and the current watermark. Prefer
a candidate that retains the narrow cursor and Team behavior with
no schema or configuration change. Compare the selected query in
the whole read on the restored copy and both synthetic shapes.
Use 20 measured observations per arm and layout, after warm-ups,
with matched Release-profile binaries and an idle, warm database.
Keep each concurrent-free sampling run below one minute. Reapply
the 20 ms cold-p95 criterion to the corrected query.

### Diagnosis

On PostgreSQL 19.0 with automatic statistics collection disabled for
the disposable cluster, the restored table had zero columns listed
in `pg_stats`. After explicit `ANALYZE azami_ledger_events`, 17 columns
had statistics. Each run used prepared statements with the production
parameters and 15 readings per mode. Each table entry shows
server-reported SQL execution time. All values exclude planning and
client transfer. Neither probe used any production connection.

| Statistics | Original RUNS mode | Median (ms) | p95 (ms) | Max (ms) |
| --- | --- | ---: | ---: | ---: |
| None | Auto | 176.212 | 184.008 | 184.008 |
| None | Forced custom | 170.019 | 179.786 | 179.786 |
| None | Forced generic | 179.864 | 191.739 | 191.739 |
| After ANALYZE | Auto | 246.022 | 259.781 | 259.781 |
| After ANALYZE | Forced custom | 0.761 | 0.979 | 0.979 |
| After ANALYZE | Forced generic | 251.494 | 262.746 | 262.746 |

The separate watermark statement stayed below 0.067 ms p95 in
every phase and mode. Auto used five custom plans before switching
to generic at execution six in both phases. With no statistics, both
plans already used the repeated bitmap/heap anti-join. The switch
therefore did not create a new latency band in that phase. After
`ANALYZE`, auto execution five took 0.808 ms: its inner scan retrieved
ended rows once, and the materialized result was revisited. The sixth
execution took 248.544 ms: the generic nested-loop anti-join ran an
index lookup and filtered all 3,753 history rows once for each of
646 qualifying outer Event rows. The statement used 1,570,907
shared-buffer hits against 659 on execution five, with zero shared
reads in both. The change in the prepared plan explains the two bands
even when the Team projection is already cached.

### SQL-only candidates

Use a derived table to deduplicate matching Team IDs before subtracting
ended Teams. Keep the Node, Event-type and exclusive cursor predicates,
and still resolve each eligible Team's latest Ledger sequence across
all its Events. The [candidate SQL](fixtures/current-recovery-contention/reoffer-grouped.sql)
changes no types, indexes, migration policy or Server settings. The
generic plan still switches on execution six. Its ended check now
runs once for the one distinct Team, and execution six uses 2,747
shared-buffer hits. Retain the single checkout snapshot and the
existing projection and delivery ordering rules.

| Candidate after ANALYZE | Mode | Median (ms) | p95 (ms) | Max (ms) |
| --- | --- | ---: | ---: | ---: |
| Original | Auto | 250.188 | 274.414 | 293.231 |
| Distinct Team IDs first | Auto | 1.180 | 1.529 | 1.545 |
| Only change to NOT IN | Auto | 247.075 | 269.951 | 275.571 |
| Original | Forced generic | 250.116 | 262.931 | 275.105 |
| Distinct Team IDs first | Forced generic | 1.213 | 1.562 | 1.986 |
| Only change to NOT IN | Forced generic | 248.592 | 254.875 | 258.869 |

Each row covers 20 executions. Forced custom p95 was 0.789 ms on
the original, 0.884 ms with distinct Team IDs first, and 0.995 ms
with only the NOT IN change. The NOT IN syntax was still planned as
a per-row subplan in the generic case, so it is declined here. The
three SQL forms returned identical ordered rows on the restored copy
at three cursor positions. A separate SQLite query check covered
duplicate registration, ended and other-Node Teams, and the latest
watermark across all Events. The original and the grouped query
returned the same three expected pages.

<a id="related-plans"></a>

### Related SQL inventory and measurements

This inspection looked for Team-level predicates at Event-row
cardinality, and for similarly correlated checks in delivery, reads
and Message writes. The follow-up compares these statements on the restored PostgreSQL 19
copy after a full `ANALYZE`. Prepare each exact SQL statement with
production parameter types and run it once per forced plan mode,
within one minute total. Use the same arguments in both modes, and roll
back diagnostic writes. Adopt another rewrite only if generic execution
is at least five times as slow and at least 20 ms slower. An unbound
statement uses the same planning rules in both modes. These are
single samples, including statements that may find no active work.

| Area | Site | Cardinality and follow-up |
| --- | --- | --- |
| Delivery | `packages/storage/src/ledger.rs:2574` | Reoffer discovery checks the Team end before grouping qualifying delivery Events. This is the measured change. |
| Delivery and Task ordering | `packages/storage/src/ledger/recovery.rs:189` | Earlier-work check uses a related `EXISTS` before deduplicating current peer seats. The outer relation is destination seats, not delivery Events. Profile separately if several seats share a destination. |
| Delivery | `packages/storage/src/ledger/recovery.rs:308`, `packages/storage/src/ledger/cancellation.rs:108` | The discovery queries page 32 registration IDs and have no SQL Team-end anti-join. Subsequent replay is separate. |
| Team and Member reads | `packages/storage/src/ledger.rs:5734` | Explicit Team/name history read applies a correlated ended check to Event rows for active-only reads. It uses a literal Event type and a scoped Team, so the observed slow plan is unverified here. It is the closest next probe. |
| Team directory and seat discovery | `packages/storage/src/ledger.rs:5758`, `packages/storage/src/ledger/enrolled_seats.rs:113`, `packages/storage/src/ledger/enrolled_seats.rs:155` | Directory scans already work with an ended-ID set. Binding history deduplicates candidate Team IDs before filtering. The legacy active-seat fallback at `enrolled_seats.rs:33` starts from Team-start Events. |
| Message announcement | `packages/storage/src/ledger/messages/announcements.rs:119` | The ended check is keyed to a Team-start Event, before per-Team reservation. It does not share the many-delivery-rows outer relation. |
| Message delivery and writes | `packages/storage/src/ledger/message_notices.rs:95`, `packages/storage/src/ledger/messages/direct.rs:1226`, `packages/storage/src/ledger/messages/direct.rs:2150`, `packages/storage/src/ledger/messages/sent.rs:109` | Predicates depend on individual delivery IDs, selected seats or Message rows. The legacy exclusion uses an Event-ID range and the claim update selects one delivery. Moving a Team-level filter cannot be substituted for these. |

The table below reports execution milliseconds, excluding planning.
Each cell is one sample, using the same copied Ledger with 3,753
Events and the same arguments within a pair. It uses an active Team
ID and a current seat from the copy, cursor zero for delivery pages,
and the most recent Member sender for the sent lists. The scan of
active directory histories takes no parameters. The older active-seat
fallback is test-only. The direct claim selected a waiting delivery,
but neither that statement nor the moved-window update changed a row
with the sampled arguments. The measurements describe that bounded
case. Every transaction was rolled back after sampling.

| Statement | Custom ms | Generic ms | Rows |
| --- | ---: | ---: | ---: |
| Explicit active Team history (`READ_DISCOVERY_HISTORIES`) | 1.600 | 1.846 | 3,753 |
| Active directory (unparameterized) | 4.128 | 3.386 | 3,753 |
| Enrolled directory | 1,784.971 | 1,848.868 | 0 |
| Legacy active-seat history (test-only) | 5.385 | 4.299 | 3,753 |
| Binding history | 3.453 | 3.534 | 3,753 |
| Binding candidate IDs | 1.090 | 0.951 | 1 |
| Earlier-window Task check | 0.070 | 0.068 | 1 |
| Deferred delivery page | 0.211 | 0.282 | 32 |
| Cancellation offer page | 0.985 | 1.503 | 18 |
| Announcement candidates | 1.012 | 1.076 | 1 |
| Direct waiting with legacy expiry filter | 18.494 | 20.127 | 60 |
| Direct claim | 0.176 | 0.105 | 0 |
| Moved-window outcome | 0.336 | 0.277 | 0 |
| Recent sent Messages | 0.753 | 0.505 | 20 |
| Undelivered sent Messages | 0.352 | 0.321 | 1 |

No additional statement met both thresholds. The direct waiting query
crossed 20 ms in generic mode by 0.127 ms, a difference of 1.633 ms
from custom. The enrolled directory exceeded the absolute threshold in
both modes, with 9,112,890 shared buffer hits in each. Its generic plan
took 1.04 times as long as custom. Leave it unchanged under this trial's
criterion. The complete pairs took about four seconds of database
planning and execution. The first invocation stopped at an invalid
test-only SQL expansion after the first three pairs. The harness was
corrected and resumed at that statement, with all three completed
pairs preserved.

| Original | SHA-256 |
| --- | --- |
| [Sanitized measurements](fixtures/current-recovery-contention/related-plans.tsv) | `7b9ce703e5a0cefa8b5a391ca54c197b2b1b0f4ecd46cbdf2e553ab55e8d9ee8` |
| [Plan comparison harness](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/current-recovery-contention/related-plans.ts) | `5002de66fb7cfdc9f1ae74d71be37d31c1a7f221d3803c18b5c65d172d53ec98` |

### Whole-read A/B after ANALYZE

Use the same optimized `Storage::pending_delivery_reoffers` fixture,
with the query selected only inside the test. A and B each have a
distinct PostgreSQL prepared statement. Alternate their order and
rotate the three layouts each round. The eight warm-up rounds are
excluded. All 20 measured pairs completed in each layout, and the
watermarks and ordered offer identities agreed. The restored copy
remained read-only during these calls.

| Ledger | Scan mode | A median / p95 / max (ms) | B median / p95 / max (ms) |
| --- | --- | ---: | ---: |
| Restored, 3,753 Events | Cold cursor zero | 460.469 / 941.306 / 1,099.649 | 26.850 / 38.593 / 40.880 |
| Restored, 3,753 Events | Cached cursor zero | 412.798 / 550.295 / 640.703 | 4.403 / 6.808 / 11.118 |
| Restored, 3,753 Events | Unchanged watermark | 0.624 / 0.891 / 1.294 | 0.504 / 0.754 / 1.506 |
| Synthetic, 1,000 of 65,000 Events in the eligible Team | Cold cursor zero | 19.741 / 28.981 / 31.262 | 18.788 / 29.670 / 29.790 |
| Synthetic, 1,000 of 65,000 Events in the eligible Team | Cached cursor zero | 14.474 / 22.813 / 25.443 | 15.633 / 21.672 / 24.829 |
| Synthetic, 1,000 of 65,000 Events in the eligible Team | Unchanged watermark | 0.675 / 0.982 / 0.997 | 0.632 / 1.019 / 1.210 |
| Synthetic, all 65,000 Events in the eligible Team | Cold cursor zero | 124.463 / 170.264 / 196.232 | 128.983 / 156.944 / 184.655 |
| Synthetic, all 65,000 Events in the eligible Team | Cached cursor zero | 14.572 / 18.324 / 20.014 | 13.906 / 22.120 / 24.626 |
| Synthetic, all 65,000 Events in the eligible Team | Unchanged watermark | 0.647 / 0.857 / 1.766 | 0.658 / 1.646 / 1.651 |

The shared runner slot was exclusive for the cohort. System load was
10.46 before and 10.37 after on 32 logical CPUs. It was higher than the
earlier unpaired run, and the restored baseline showed substantial
variation. Its cold minimum was 296.316 ms versus 16.578 ms with the
grouped query. The concentrated candidate's cold minimum was 88.077 ms,
still above 20 ms. The paired measurements describe both arms on the
same conditions. These data do not compare the two experiment dates
as though machine load were identical.

The PostgreSQL plan cohorts took 7 s without statistics, 6 s after
`ANALYZE`, and 17 s for SQL candidate comparison. The whole-read cohort
sampled for 36.074 s and used a 38 s slot including synthetic fixture
setup. The release-profile executable SHA-256 was
`0f4091126aa2daf053b84b34ee8d7431f54f5c91460cd6fb7acb179c00e9463b`.
Preparation stopped before measurement when the tool shim rejected the
temporary checkout and when Rust formatting found an unclosed test
delimiter. No interrupted timing samples were mixed into the journals.

### Decision and remaining scheduling threshold

Prefer the [SQL-only patch](fixtures/current-recovery-contention/reoffer-grouped.patch)
first. It changes nine added and seven removed lines in the one query,
retains the same columns and parameter types, and leaves `ANALYZE`
and plan choice to normal database operation. The shared Worker fence
test returned the same results on SQLite and PostgreSQL 19 with each
query. It covers an ended Team, a second Node, repeated Events for
one offer, and a cursor between registration and reservation.
Keep the cancellation
index declined. Do not begin scheduling implementation in this trial.

After the SQL correction, the 65,000-Event cold p95 still exceeded
20 ms. The threshold was exceeded, but the lead declined scheduling
separation. The excess occurs on the first read without a history
cache. Ordinary delivery uses a separate path, and a demonstrated
delay in live cancellation or deadline processing is needed to justify
adding roughly 50 lines of concurrency to recovery. Reopen when such
processing on a real Ledger waits at least 100 ms behind this read.
Unchanged scans had p95 below 2 ms in all measured layouts.

<a id="node-directory"></a>

### Node directory and local administration

In `e32971fc3`, the 1.8 s measurement came from
`READ_ENROLLED_DIRECTORY_HISTORIES`, the Team list for an unseated
registered Node. `coordinator_teams_sql!`, shared by local Node
inventory and the read inside Node revocation, used a different SQL
statement. The read inside revocation runs under the writer. The
1.8 s observation came from the read-only directory.

On the same private PostgreSQL 19 copy after `ANALYZE`, the enrolled
directory took 1,820.997 ms. Its inner run index scan probed for a
matching Node and start type once per Event in the outer relation
(3,753 loops, 9,112,284 shared buffer hits in that scan). There was
no matching start for the sampled Node. Materializing the candidate
Team IDs stops the repeat probing and preserves the active-Team filter.

Local Node inventory took 11.829 ms and the revocation read took
9.497 ms. In both plans the start join ran 17 index probes and
discarded 3,752 non-start Events per probe. The recursive placement
stage took 0.986 ms and 0.844 ms, respectively. The starts are now
filtered and the coordinator Role is decoded once per matching Team.
The new plan collected the one Team start in 0.443 ms for inventory and
0.281 ms for revocation. Plan timing includes JSON conversions
within each stage.

The comparison used the same restored copy with 3,753 Events, six
registrations and 13 projected seats. It used the same Node, origin,
cursor, limit and clock value per pair and alternated execution order.
The prepared statement for each arm used the normal plan policy.
The benchmark times SQL execution only, including the revocation
lookup but excluding the administrative transaction and commit.
All 20 pairs per statement completed in 38.709 s, with equal ordered
output for each statement. There were four inventory rows, one
revocation row, and no enrolled directory rows for the sampled Node.

| Statement | Before median / p95 / max (ms) | After median / p95 / max (ms) |
| --- | ---: | ---: |
| Local Node inventory | 9.320 / 10.483 / 10.607 | 1.227 / 1.390 / 1.648 |
| Revocation's coordinator-seat lookup | 9.274 / 10.522 / 10.886 | 1.166 / 1.396 / 1.559 |
| Enrolled Team directory | 1,798.360 / 1,897.809 / 1,985.174 | 0.312 / 1.388 / 1.742 |

The product change uses existing history and placement columns. The
shared fixture returned the same results with both query versions on
SQLite and PostgreSQL 19. It checks unnamed Teams, the coordinator's
rebound placement and omission of an ended Team.

| Original | Contents |
| --- | --- |
| [Plan harness](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/current-recovery-contention/node-directory-plan.ts) | Extracts the three production statements from the two source directories and compares their plans and rows. |
| [Samples](fixtures/current-recovery-contention/node-directory-samples.tsv) | All 120 timed SQL executions. |
| [Plan traces](fixtures/current-recovery-contention/node-directory-plans.tsv) | Plan nodes, loops, row counts, execution time and buffers. |

### Reproduction and originals

The SQL plan probe reads the original statements from the checkout.
Supply `AZAMI_REOFFER_RESTORED` for the disposable loopback copy and
`AZAMI_TEST_POSTGRES_DISPOSABLE=1`. Run its `restored` phase before
any statistics are built, then explicitly analyze the test table
and run the `analyzed` and `compare` phases. Each phase uses a fresh
connection for each mode. The statistics gates reject a mislabeled
before or after run. The Rust comparison builds on the same three
disposable PostgreSQL fixture variables as the unpaused run.

```sh
fixture=docs/experiments/server/fixtures/current-recovery-contention
AZAMI_PLAN_PHASE=restored bun run "$fixture/explain-reoffer.ts"
# On the disposable restored copy only, run ANALYZE azami_ledger_events.
AZAMI_PLAN_PHASE=analyzed bun run "$fixture/explain-reoffer.ts"
AZAMI_PLAN_PHASE=compare bun run "$fixture/explain-reoffer.ts"
ruby "$fixture/apply-reoffer-ab.rb" "$fixture/reoffer-grouped.sql"
cat "$fixture/reoffer-ab-probe.rs" >> packages/storage/src/ledger/delivery_scan_tests.rs
cargo test --locked --release -p azami-storage --lib --features test-fixtures --no-run
timeout 60s "$test_binary" --exact ledger::delivery_scan_tests::measure_postgres_reoffer_query_ab --ignored --nocapture
```

| Original | SHA-256 |
| --- | --- |
| [Plan probe](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/current-recovery-contention/explain-reoffer.ts) | `81d834c5e1831dc90b9488012f60a5a30ab7a152e4ca51a75ba70e8251e3f3ca` |
| [Plans before ANALYZE](fixtures/current-recovery-contention/reoffer-plan-restored.jsonl) | `16dec5efff1515096efecc045afc24d40e49dfac1079d054dd76bfdd72df2721` |
| [Plans after ANALYZE](fixtures/current-recovery-contention/reoffer-plan-analyzed.jsonl) | `7ab564a727b1408fd886d45d3699350e41bd6e81fe5fef6f9b053654704d4d24` |
| [SQL candidate comparison](fixtures/current-recovery-contention/reoffer-plan-compare.jsonl) | `92cc8f8a441b099b8879231efec2cf405f951097eb0ec9595bca71533addceae` |
| [Whole-read samples](fixtures/current-recovery-contention/reoffer-query-ab.txt) | `c450846746a4958abb96fbb0a0711d745d576181312ee012c1d79efd04685b6a` |
| [Test-only SQL selector](fixtures/current-recovery-contention/apply-reoffer-ab.rb) | `3bf642b385889c8b5fa704db904d22e7149df141853bfa1d0ed30e48ee34214b` |
| [Whole-read fixture](fixtures/current-recovery-contention/reoffer-ab-probe.rs) | `4cd2a06697a99b735279c9d37918ea4cba6d9b6b31f04ea8a7e8a894dd8a93c7` |
| [Candidate SQL](fixtures/current-recovery-contention/reoffer-grouped.sql) | `e4901fe3e7fd00712cbb7e4c24bbda277bc7930113ad98e811e17aee4a88dc44` |
| [Candidate patch](fixtures/current-recovery-contention/reoffer-grouped.patch) | `37a6b4e53904aff4054a343e7abdf5c961aec123653a9575620124c923434021` |

The disposable PostgreSQL listener stopped. Its data directory, the
transferred backup, connection settings and the temporary build
target were removed. The public journals contain aggregate counts,
plan node types, buffers and times. The original backup stayed
outside the experiment and no product code was changed.
