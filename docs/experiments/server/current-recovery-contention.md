+++
[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Separate reoffer discovery from other recovery offers"
status = "On hold"
reason = "With a 75 ms reoffer pause, the independent cancellation offer p95 fell from 79.754 to 0.785 ms. Keep the change scoped to the recovery stream."
revisit_when = "Verify deferred Task ordering, generation replacement, and read-error behavior before adopting the one-scan change."
anchor = "scheduling"

[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Index the current cancellation discovery query"
status = "On hold"
reason = "The partial index improved cancellation query p95 from 2.440 to 0.005 ms on SQLite and from 4.700 to 0.226 ms on PostgreSQL 19. Adoption needs an additive migration policy for existing Ledgers."
revisit_when = "Rehearse an additive index build on a retained Ledger with writers stopped and confirm ordered pages and the migration boundary."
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
+++

# Recovery contention and cancellation discovery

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
| [Index sampler](fixtures/current-recovery-contention/measure-index.ts) | `cd3c502b0036b3b06d88ea75b2282d7afbcd5a93c9e0e919eef00511dff2aa9e` |
| [Disposable cluster runner](fixtures/current-recovery-contention/run-postgres.sh) | `71b9ae1d3e1c47f54ef46c4308ad694e20dd753fe8d952026b7a81fa4e9220bf` |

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

Recommend the partial index as a separate storage change, subject to an
additive migration rehearsal. The index itself takes three SQL lines
per backend. The current release validator expects one frozen
migration in `packages/storage/src/compatibility.rs:34`. Reusing the
existing migration therefore changes a recorded checksum. Keep
`0001` intact and budget a few dozen lines of explicit forward
migration and validation code plus upgrade tests. The full build's
maintenance duration and exact implementation size remain unmeasured.

Both recommendations are pending implementation decisions. The
scheduling invariant is independent of machine speed, but the
measurements and query plans depend on the workload, platform and
database statistics.

## Revisit conditions

Before integrating the Server change, repeat the scheduling fixture and
require correct ordering when an earlier Task shares the destination.
Also cover generation replacement during the read and failure of the
background read. Use a representative measured reoffer overlap if
estimating production latency.

Before integrating the index, build it on a disposable retained Ledger
with the writers stopped. Confirm identical pages at cursor zero,
between notices and after the last notice, and report build duration and
durable mixed-workload commit cost.

### Cleanup

The scheduling fixture closed its temporary SQLite databases. The
PostgreSQL fixture stopped its listener, removed the disposable cluster,
and retained its initialization and shutdown logs outside the repository.
The documented byte digests cover the publishable originals. The Server
prototype was restored after preserving the overlay.
