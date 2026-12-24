+++
[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Survey PostgreSQL statements and Server and Worker lifecycle costs"
status = "On hold"
reason = "Qualified SQL plans stayed below 2 ms p95. The consecutive reconnect result has a separate decision."
revisit_when = "Repeat the SQL comparison on a larger, skewed restored Ledger if the related workflow reaches 100 ms p95. Qualify write forms with their transaction prerequisites."

[[trials]]
date = "2026-12-24"
topic = "server"
trial_kind = "latency"
title = "Shorten Worker reconnect after consecutive cuts before renewal"
status = "Declined"
reason = "The measured 2 s wait followed repeated cuts before renewal. Probing sooner could send more reconnect attempts to a struggling Server."
revisit_when = "Reopen when real incident logs show repeated cuts before renewal and a user-visible recovery delay. Reproduce the consecutive-cut cohort and compare recovery latency and retry counts under an unavailable Server."
anchor = "consecutive-reconnect-decision"
+++

# PostgreSQL statements and Server and Worker lifecycle

> Historical fixture source at `0f062f052`: [`docs/experiments/server/fixtures/server-storage-latency`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/server/fixtures/server-storage-latency).

## Preregistration

Inventory SQL in storage source and migrations. Use the shipping Server and
Worker revision 8c113feb. Compare custom, generic, and automatic prepared
plans on the same analyzed PostgreSQL 19 restoration. Exclude the 15
previously measured statements, the reoffer RUNS query, and the ongoing
Node directory work. Keep backend-specific and non-plannable items in the
inventory. Use representative restored keys when available. Mark missing
rows or unsupported dynamic expansions, and keep failed statements out
of latency distributions. Keep rollback-only writes separate from reads.

Use one untimed warm-up and at least 20 timed successful samples per
reported distribution, with at least 10 consecutive executions of the same
prepared statement per connection in auto mode. Compare times on repeated
custom executions for ordinary variance. Use median and nearest-rank p95.
Treat p95 at least 100 ms as a candidate and median or p95 at least 500 ms
as requiring a fix. Keep serial cohorts below two minutes and hold the
shared runner slot and the agreed exclusive lock around timing. Only take
the reserved quiet host window as decision-grade evidence. Preserve failed
and incomplete cohorts. Record WAL, CPU and RSS separately for lifecycle
and maintenance. The experiment changes no product behavior.

## Conditions

- Product build `8c113febfe2abf9a5fa2c9a7b9ade424992444ea`, SHA-256
  `2cbc17c0bbe9eaf16971215d2724b7ce76424a459f153663e85ac1c31ea2429d`.
  The recording branch starts at `633726104fb28ebabbd9a5b13afd2a52c9fff7a4`.
  There are no differences in storage, Server, or Worker source between
  these two revisions.
- macOS 27.3 arm64 developer host, 18 logical CPUs, 64 GiB RAM, Bun
  1.5.0. PostgreSQL 19.0 in a two-vCPU arm64 Colima guest with 8 GiB.
  SQL and process tests use separate PostgreSQL instances in the same
  guest, one at a time. Both copies restore the same stopped archive
  and run `ANALYZE`. The restored ledger has 3,753 Events with maximum
  sequence 3,753. The restricted archive SHA-256 is
  `5c92d72147e3647c4c61128cacf41e415b8787f2c92a32461d6f974a0a51ec7a`.
- The Server runs as a native foreground process with a loopback API
  and health address. The Worker runs in a private PTY and gets a unique
  enrolled fixture Node with no live seat or delivery destination. Its
  local files and credentials belong to the fixture. The transport
  fault closes only a loopback relay controlled by the probe. The
  first-cut cohort restarts the Worker between samples. The
  consecutive-cut cohort keeps one Worker and does not wait for a
  heartbeat between faults. The typed Worker recovery event is used
  for timing. The initial terminal notice gates readiness outside the
  measured interval.
- Run read statements against the analyzed copy. Run diagnostic DML
  under rollback. This measures the statement and any invoked triggers.
  It does not include a successful product COMMIT. Identity sequences
  can advance across rolled-back statements in the disposable copy.
  Runtime-dependent SQL appears at its source location even when a
  standalone prepared plan cannot be qualified. The probe supplies
  existing restored keys where possible. Empty, refused, and
  unexercised cases do not establish the cost of a successful write.
- Measure the periodic path as one complete idle window long enough
  for the known 10, 30, and 60 second schedules to fire. CPU and RSS
  are sampled via process counters and PostgreSQL guest CPU via the
  container cgroup. PostgreSQL statement counts include nested
  statements. Its timing is database execution time and is separate
  from process CPU or end-to-end latency.

### Scope and evidence gaps

The inventory lists executable literals, SQL fragments, composed
variants, indirect call sites, migrations and isolated test fixtures.
The prior 15 PostgreSQL forms are identified by source in the
preregistration. This also excludes the in-progress Node Team listing
and the reoffer RUNS query. No scheduling separation or cancellation
index is being reconsidered.

Several forms need Rust runtime context, target-set cardinalities or a
preceding write in the same transaction. SQL-only execution is an
isolation probe for the generated statement, with representative
archived keys where they can be resolved. It excludes protocol time,
application replay, result decoding and COMMIT. Failed binds,
unsupported standalone syntax and unexercised branches are retained,
without substituting those attempts for successful samples.

## Results

### Reference preflight outside the quiet window

Early inventory generation stopped on a quoting error before emitting
the inventory. An early Worker fault was injected after the Server
subscription trace but before the Worker reported a connected state,
and the probe expired waiting for a reconnect event. Use the
foreground Worker’s initial terminal notice before injecting the
first fault in each process. Later preflights completed with that
condition. Reference observations do not drive the latency decision.

### Quiet-window cohorts

| Cohort | Local time (UTC+09) | One-minute load at entry | Runner exit |
| --- | --- | ---: | ---: |
| Server and Worker | 17:20:29–17:21:10 | 1.87 | 0 |
| SQL plans | 17:21:19–17:21:24 | 1.56 | 0 |
| Sustained idle | 17:21:31–17:22:37 | 2.01 | 0 |

The shared runner and the common timing lock serialized these cohorts
with other measurements. Load is the host’s observed load, with no CPU
affinity or flat-load guarantee. The Server and Worker cohorts each
completed the one warm-up and all 20 timed observations for each form.
Tails describe these small samples.

| Stage | p50 (ms) | p95 (ms) | Max (ms) | Success / attempted |
| --- | ---: | ---: | ---: | ---: |
| Server spawn to Ready | 37.914 | 39.923 | 40.706 | 20 / 20 |
| Last successful Ready HTTP round trip | 9.779 | 12.351 | — | 20 / 20 |
| Server SIGTERM to exit | 4.621 | 5.047 | 5.502 | 20 / 20 |
| Worker first cut after initial subscription | 150.289 | 201.509 | 207.525 | 20 / 20 |
| Worker first-cut scheduled wait | 145.000 | 196.000 | — | 20 / 20 |
| Worker first-cut attempt to Server subscription | 2.821 | 4.226 | 4.388 | 20 / 20 |
| One Worker with consecutive cuts before renewal | 2,007.681 | 2,008.931 | 2,009.362 | 20 / 20 |
| Consecutive-cut scheduled wait | 2,000.000 | 2,000.000 | 2,000.000 | 20 / 20 |
| Consecutive-cut attempt to Server subscription | 5.197 | 5.993 | 6.180 | 20 / 20 |

The Server Ready timings are on an already restored Ledger. Process
spawn to the migration-stage log had p50 6.580 ms. The database open
and migration check up to reader registration took p50 22.995 ms,
and registration through the API listener took p50 7.343 ms. These
are log-observed boundaries and overlap the successful health HTTP
round trip. They should not be added to that round trip. Server
process CPU at Ready was p50 10 ms (host process counter precision
10 ms) and RSS was p50 19.55 MiB. The 21 start/stop cycles, with no
Worker, advanced the PostgreSQL WAL insertion point by 36,256 bytes
in aggregate.

After one cut the timed Worker cohorts observed p50/p95 disconnect
detection of 0.176/0.222 ms with a fresh Worker and 0.385/0.504 ms
with repeated cuts. The attempt-to-subscription interval includes
the loopback transport, Handshake, and Server subscription handling.
The fresh-Worker cohort registered the following statement deltas
after setup: 31 Ledger Event statements, 82 Worker registration
statements, and 217 other statements (2.202 ms total PostgreSQL
execution). The measured reconnect interval advanced the WAL insert
point by zero. The consecutive cohort had 530 statement calls and
8.945 ms aggregate PostgreSQL execution, and advanced WAL by 25,552
bytes during the cohort. Three periodic reader renewals and background
maintenance occurred inside that longer interval. These unsplit
WAL totals do not isolate recovery writes. This fixture establishes
recovery of the subscription and its SQL work on a restored Ledger.
There was no live delivery destination on the Node.

### PostgreSQL custom and generic plans

The [source inventory](fixtures/server-storage-latency/sql-inventory.tsv)
contains 1,141 source entries, including source literals, source
fragments, generated variants, indirect sites, migration statements
and checked-in test fixtures. The selected 247 distinct candidate
shapes include single-value and bounded-list variants of dynamic SQL.
230 shapes completed every applicable arm: 200 parameterized shapes
completed custom, generic and auto, and 30 unparameterized shapes
completed the plain planning path. In total, 630 distributions had
20 samples after their warm-up. All 13,230 warm-up and timed successes
are retained. The remaining 17 shapes produced 37 prepare or execution
errors. They are identified by source and SQLSTATE in the evidence.
These include enrollment or content writes missing transaction
prerequisites, duplicate keys, and source fragments that were submitted
without their containing CTE. The latter include fragments of
`packages/storage/src/postgres/baseline_catalog.sql`. No failed outcome
is represented as a low latency. Runtime expansions left in the
inventory without a plan sample remain unqualified.

189 of the 200 converged auto probes selected generic on execution
six. At the measured arguments the 200 custom/generic pairs agreed
on the plan root's returned row count. The maximum absolute observed
planning-plus-execution p95 was 1.836 ms, for the current binding’s
committed history read at `packages/storage/src/ledger.rs:5741`
with 3,753 returned rows. Custom p50/p95 was 1.531/1.748 ms, generic
was 1.647/1.836 ms, and auto was 1.535/1.725 ms. The greatest generic
minus custom median difference was 0.123 ms in report purge candidate
selection at `packages/storage/src/ledger/report_content.rs:169`.
The maximum absolute within-arm difference between the two sequential
10-sample medians was 0.087 ms. Small differences at this scale are
descriptive. None of the qualified SQL distributions reached 100 ms.
The data cover the stated binds and restored size, including zero-row
cases. They do not qualify arbitrary parameters, unmeasured branches,
or the cost of application replay over the rows.

### Idle Server and Worker

One 66.213 s idle cohort returned exit 0. It yielded 22 RSS
observations. The Server used 120 ms CPU and the Worker 30 ms CPU over
that window. Their RSS p50/p95 was 33.23/33.28 MiB and 18.41/18.42 MiB.
The PostgreSQL container used 509.218 ms CPU, including probe work.
The WAL insert point advanced by 920 bytes. The statement delta
included 1,737 calls and 280.233 ms PostgreSQL execution with nested
statements counted. The observed reader-renewal bucket contains six
one-row writes and 0.348 ms execution. The message-body and
report-content buckets returned zero rows with eight and three
statement calls. The idle Node still triggered scans: 66 direct
delivery statements, 68 Ledger watermark statements, and one call
in the excluded reoffer RUNS bucket. These are traffic and work
counts for the observed period. No per-tick tail is inferred from
one 66-second window.

## Decision

### Consecutive reconnect decision

On 2026-12-24, the maintainer declined to shorten this backoff. In the
isolated loopback fixture, the first cut after subscription recovered in
150.289 ms median (201.509 ms p95). Consecutive cuts before heartbeat
renewal took 2,007.681 ms median (2,008.931 ms p95). All 20 samples in
each cohort recovered. For consecutive cuts the Worker scheduled a
2,000 ms wait, and the attempt-to-subscription interval was 5.197 ms
median, including transport, Handshake, and Server subscription handling.
The timing distributions are specific to this fixture.

The Worker resets the delay only after heartbeat renewal. If the connection
keeps dropping before then, each retry advances the delay up to its 2 s
limit. The [existing early probe](../worker/established-reconnect-first-probe.md)
applies after renewal. Extending it to short-lived subscriptions could send
more reconnect attempts to a struggling Server. The decision keeps the
existing schedule. No shorter-wait candidate was measured.
[Retry loop](../../../apps/worker/src/connection.rs#L702)

There is no additional SQL latency candidate on the qualified
snapshot. Leave the excluded reoffer and Node directory work with
their existing owners. There is no measured justification here for
an index or scheduling change, or for removing maintenance.

## Revisit conditions

Reopen the reconnect decision when real incident logs show repeated cuts
before renewal and a user-visible recovery delay. Then repeat both
Worker cohorts with 20 observations per cohort. Compare
disconnect-to-recovery p95 and the connection-attempt count during
a stalled Handshake and sustained outage. Require a consecutive-cut
p95 below 500 ms and a bounded attempt rate. Verify that one correct
generation resumes delivery in a disposable fixture.
For unqualified write forms, replay their transaction prerequisites
before making latency claims. Repeat the SQL comparison with a
larger and skewed restored Ledger if the relevant end-to-end
workflow reaches 100 ms p95.

## Reproduce and inspect the originals

From the pinned compatible checkout, prepare two disposable PG19
databases named `latency_restored`, bound to loopback on different
ports. Restore the same archive to each and run `ANALYZE`.
For the lifecycle instance, preload and create `pg_stat_statements`
with `pg_stat_statements.track=all`. Keep the loopback PostgreSQL URL
in `AZAMI_LATENCY_DATABASE` and keep it private. Use a native release
executable from the pinned build.
Run each timed command serially inside the shared runner and a common
exclusive measurement lock.

```sh
fixture=docs/experiments/server/fixtures/server-storage-latency
bun "$fixture/inventory.ts" > "$stage/inventory-final.jsonl"
run-heavy-check -- /usr/bin/lockf -k "$quiet_lock" \
    bun "$fixture/plan-sweep.ts" "$stage/inventory-final.jsonl" 0 999 trial \
    > "$stage/plans-quiet.jsonl"
# Select the separate lifecycle PostgreSQL URL before this cohort.
for mode in server fresh-worker worker idle; do
    run-heavy-check -- /usr/bin/lockf -k "$quiet_lock" \
        bun "$fixture/lifecycle.ts" "$mode" "$release_binary" 21 \
        > "$stage/$mode-quiet.jsonl"
done
bun "$fixture/summarize.ts" "$stage"
```

Set `AZAMI_PG_CONTAINER` and optionally
`AZAMI_PG_DOCKER_CONTEXT` for the guest CPU observation.

| Original | SHA-256 |
| --- | --- |
| [SQL inventory](fixtures/server-storage-latency/sql-inventory.tsv) | `a8ff1f5cd37df46e5c0dfb80dda68ad40a58868863afaa9edc1bc82ed032b56b` |
| [SQL and lifecycle summary](fixtures/server-storage-latency/summary.tsv) | `89477d491b87f6518794dd7f6962ab3b13be9dc65ab7131d3cd08209695960a1` |
| [SQL plan samples, gzip JSONL](fixtures/server-storage-latency/plan-samples.jsonl.gz) | `723a687843327369d01354ae50fcb8a4acfd320d048fdf0879d7110ceadec925` |
| [Lifecycle and idle samples](fixtures/server-storage-latency/lifecycle-samples.jsonl) | `566b5ea893132df98b8d349a33e35b9c69c02f64a22352648b2ae56d2fd911f9` |

The disposable listeners, both PostgreSQL containers, and their
dedicated Colima guest stopped. The original archive stayed in its
protected location. Restricted archive access is available through
the project maintainers with the checksum above. The public
fixtures contain source SQL and aggregate timings without archived
arguments, Message bodies, workstation names, or credentials.
