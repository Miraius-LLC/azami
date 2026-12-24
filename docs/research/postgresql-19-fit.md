# PostgreSQL 19 and the Azami Ledger

Audit date: 2026-12-16. Azami revision: `ec282484`. PostgreSQL **19** is
a generally available major release, published on 2026-11-19. The current
minor is **19.0**. The corresponding current minors for 18 and 17 are
18.7 and 17.12. This audit follows the final release notes for both majors.
[Versioning policy](https://www.postgresql.org/support/versioning/) ·
[18 release notes](https://www.postgresql.org/docs/18/release-18.html) ·
[19 release notes](https://www.postgresql.org/docs/19/release-19.html)

**Fit.** Azami already runs its PostgreSQL CI on major 19. Most additions
are improvements to an existing execution or operational path. They do
not make independent SQLx exchanges parallel, shrink the Event history
sent back to Rust, or remove the writer fence. The main opportunities
remain using a verified Team history once per operation and reducing
serial exchanges. The earlier measurements found that page-local
restoration reduced database ingress from 141–251 to 9–11 MiB/s in a
three-Worker fixture. The separate latency study measured SQL exchanges,
replay and protocol boundaries, and left residual SQL round-trip work
open. Both are workload-specific results.
[Reuse Team restoration](../experiments/storage/restore-team-once.md) ·
[Seated command latency](../experiments/storage/live-read-latency.md)

## What Azami uses

PostgreSQL 19 is Azami's minimum supported PostgreSQL version. Consider features
available in 19 on measured merit. Revisit managed services when they offer 19.

| Area | Evidence at the audited revision |
| --- | --- |
| Write boundary | [PostgreSQL adapter](../../packages/storage/src/postgres.rs#L293) takes a two-integer transaction advisory lock before Ledger mutations. It also takes the same fence in the migration transaction after acquiring SQLx's separate migration lock. Event rows are appended and Command results reference bounded sequence ranges. [Current Ledger baseline](../../packages/storage/migrations/postgres/0001_v003_baseline.sql#L9) |
| Reads | [Ledger read transaction](../../packages/storage/src/ledger.rs#L129) opens a read-only Repeatable Read snapshot. [History SQL](../../packages/storage/src/ledger.rs#L4207) filters Team and sequence, then selects full Event envelopes, including text `transition`. A B-tree on `(run_id, sequence)` matches the range. [Member discovery](../../packages/storage/src/ledger.rs#L4110) streams ordered Team histories. [Server reads](../../apps/server/src/formation_reads.rs#L150) dispatch to application reads with verified scope. A single plan can still read and serialize the full history. [Repeatable Read](https://www.postgresql.org/docs/19/transaction-iso.html#XACT-REPEATABLE-READ) |
| Task and Worker wakeups | [Task wait](../../apps/server/src/workers/formation_entry.rs#L1215) subscribes before its read, to a [process-local broadcast](../../apps/server/src/workers/registry.rs#L184). Worker delivery also uses the registry subscriptions, observations and recovery reads. No application PostgreSQL `LISTEN`, `NOTIFY`, `pg_notify` or SQLx `PgListener` call was found. [Worker subscription](../../apps/server/src/workers.rs#L746) · [PostgreSQL NOTIFY](https://www.postgresql.org/docs/19/sql-notify.html) |
| Driver, pool and trust | [Workspace dependency](../../Cargo.toml#L42) pins SQLx 0.9.1 with Tokio and Rustls. [Adapter startup](../../packages/storage/src/postgres.rs#L222) first validates with one connection, closes it, then opens a pool. SQLx defaults are max 10, min 0, acquire timeout 30 s, idle timeout 10 min and lifetime 30 min. The migration path sets timeouts from its startup deadline. Runtime pool defaults are separate from statement timeouts. Remote DB setup documents `verify-full` and a trusted CA. A remote Azami API uses a separate TLS and bearer-auth boundary. [SQLx pool source](https://github.com/transact-rs/sqlx/blob/v0.9.1/sqlx-core/src/pool/options.rs#L145-L165) · [URL settings](https://docs.rs/sqlx/0.9.1/sqlx/postgres/struct.PgConnectOptions.html) · [Deployment guidance](../operations/server.md#start-with-postgresql) · [API TLS](../../apps/server/src/lib.rs#L612) |
| Deployment and verification | The [server guide](../operations/server.md#start-with-postgresql) specifies 19 for deployment. The [development guide](../development.md#continuous-integration) and [ADR 0005](../adr/0005-storage-and-speed.md#ledger-and-retention) use 19 as the test baseline. Neither test reference states a separate minimum. [CI](https://github.com/Miraius-LLC/azami/blob/ec282484fd8dc862cffc6d947828855deb715c77/.github/workflows/ci.yml#L19) uses `postgres:19` and separate disposable databases for selected ignored tests. The [image smoke](../../.github/workflows/server-image-check.yml#L123) uses `postgres:19-bookworm`. The [test target guard](../../packages/storage/src/postgres.rs#L36) requires a disposable marker and checks remote TLS and URL restrictions. The lab here used a fresh 19.0 cluster, a private Unix socket, migration 0003 and synthetic data. |

The **18+** and **19+** labels identify the first PostgreSQL major with
each feature. Both are within the PostgreSQL 19 baseline.

## A. Available automatically under the stated conditions

| Change | When it helps Azami | Official source |
| --- | --- | --- |
| **18+** B-tree skip scan and improved join planning | Skip scan is cost-based and can help when conditions on later columns allow skipping much of an index with few leading values. The hot history query binds `run_id` already, as does the Message inbox for both recipient keys before scanning sequence. Keep the existing indexes. PG19's additional anti-join planning can help a qualifying candidate query such as the recovery anti-join, but no plan gain was verified there. | [18 indexes](https://www.postgresql.org/docs/18/release-18.html#RELEASE-18-INDEXES) · [Multicolumn indexes](https://www.postgresql.org/docs/19/indexes-multicolumn.html) · [19 optimizer](https://www.postgresql.org/docs/19/release-19.html) |
| **18+** async read I/O and **19+** improved read-ahead and worker scaling | The default `io_method=worker` can help eligible sequential and bitmap heap scans or maintenance when blocks need I/O. PG19 changes the worker pool dynamically. A warm narrow index lookup or a query dominated by network or serialization gets little benefit. This does not speed up the application writer fence or eliminate WAL flushes. The measured history plan was bitmap plus sort, but it had zero shared-buffer reads in the sample. | [18 performance](https://www.postgresql.org/docs/18/release-18.html) · [19 performance](https://www.postgresql.org/docs/19/release-19.html) · [I/O settings](https://www.postgresql.org/docs/19/runtime-config-resource.html#RUNTIME-CONFIG-RESOURCE-IO) |
| **19+** LZ4 TOAST default on LZ4-enabled builds | Applies to compressible new or rewritten variable-width values using the column's default codec. Existing values retain their stored codec. Small inline Events rarely exercise this path. The warm, deliberately TOAST-heavy synthetic fixture reduced median 5,000-Event DB execution from 28.745 to 17.547 ms and relation size by 23.3%. There was no measurement of real Event size distribution, SQLx latency or WAL size. | [19 release notes](https://www.postgresql.org/docs/19/release-19.html) · [TOAST](https://www.postgresql.org/docs/19/storage-toast.html) · [Client settings](https://www.postgresql.org/docs/19/runtime-config-client.html) |
| **19+** visibility map on eligible table scans and faster foreign-key checks | A qualifying table scan can mark eligible heap pages all-visible, which helps later index-only probes when the needed columns are already in the index. Full Event envelopes still need the heap and sometimes TOAST. Faster FK checks can apply to Command ranges, retained report bodies and Message body/notice references when they are checked. No Azami-specific gain from either mechanism was measured. | [19 release notes](https://www.postgresql.org/docs/19/release-19.html) · [Index-only conditions](https://www.postgresql.org/docs/19/indexes-index-only-scans.html) · [Foreign keys](https://www.postgresql.org/docs/19/ddl-constraints.html#DDL-CONSTRAINTS-FK) |
| **19+** lock log and cumulative advisory counters | `log_lock_waits` now defaults on. The new `pg_stat_lock` view aggregates successful waits longer than the waiting session's `deadlock_timeout` by lock type across the cluster. A subthreshold or timed-out wait does not increment the counter. Use `pg_locks` and `pg_blocking_pids` for the current blocker and Azami traces for per-command cost. Our fixture reproduced these distinctions. | [Log defaults](https://www.postgresql.org/docs/19/runtime-config-logging.html) · [Cumulative stats](https://www.postgresql.org/docs/19/monitoring-stats.html#MONITORING-PG-STAT-LOCK-VIEW) · [Current locks](https://www.postgresql.org/docs/19/view-pg-locks.html) |
| **18+** checksums on fresh clusters | Stock `initdb` enables data checksums, confirmed on the disposable 19.0 cluster. Existing clusters keep their setting and checksum modes must match for `pg_upgrade`. Checksums detect physical page corruption on reads. They do not validate Event order, authorization, completeness or backup recovery. | [18 migration notes](https://www.postgresql.org/docs/18/release-18.html) · [pg_checksums](https://www.postgresql.org/docs/19/app-pgchecksums.html) |

## B. Configuration and operating choices

| Setting or tool | Upstream default and recommendation | Risk and official source |
| --- | --- | --- |
| Slow query attribution and I/O | `shared_preload_libraries` is empty by default. On a diagnostic deployment, preload and create `pg_stat_statements`, keep `compute_query_id=auto`, `pg_stat_statements.track=top` and `track_planning=off`. Use deltas of calls, total execution time, rows, shared blocks and WAL. Compare to Azami spans for wire and replay cost. Use `track_io_timing` and `track_wal_io_timing` only for a bounded investigation, both off by default. PG18+ adds byte counters and WAL rows to `pg_stat_io`. | Preload needs a PostgreSQL restart and extensions may need provider support. Timing and planning stats add overhead. Restrict monitoring access and keep query text privately. [pg_stat_statements](https://www.postgresql.org/docs/19/pgstatstatements.html) · [I/O statistics](https://www.postgresql.org/docs/19/monitoring-stats.html#MONITORING-PG-STAT-IO-VIEW) · [Preloading](https://www.postgresql.org/docs/19/runtime-config-client.html#GUC-SHARED-PRELOAD-LIBRARIES) |
| Slow plans and log hygiene | `auto_explain.log_min_duration=-1` and `log_analyze=off` by default. If aggregate stats show a slow query, use a short supervised diagnostic with a time threshold and sampling, or run `EXPLAIN (ANALYZE, BUFFERS, WAL)` in the lab. With statement logging, set `log_parameter_max_length=0` and retain `log_parameter_max_length_on_error=0`. For auto_explain also set its parameter limit to 0. | Ordinary statement logging can expose all bind values by default. SQL text or error context can still expose data. EXPLAIN ANALYZE executes the statement. Keep production SQL logging off unless needed and protect logs. [auto_explain](https://www.postgresql.org/docs/19/auto-explain.html) · [Logging](https://www.postgresql.org/docs/19/runtime-config-logging.html) · [EXPLAIN](https://www.postgresql.org/docs/19/sql-explain.html) |
| Timeouts | `lock_timeout`, `statement_timeout`, **17+** `transaction_timeout`, `idle_in_transaction_session_timeout` and `idle_session_timeout` default to 0. `deadlock_timeout` defaults to 1 s and controls deadlock checks and slow-lock visibility, not lock cancellation. Leave runtime defaults until actual timeout/queue patterns justify a per-role or per-transaction limit. Azami already scopes migration lock and statement limits to the startup budget. | Settings below valid writer waits, migration times or idle pool lifetimes cause errors or disconnects. Check failure classification and uncertain-write recovery before rollout. A short idle-in-transaction backstop can protect VACUUM, but still kills a legitimately delayed snapshot. [Timeouts](https://www.postgresql.org/docs/19/runtime-config-client.html) · [Lock management](https://www.postgresql.org/docs/19/runtime-config-locks.html) |
| DB authentication and TLS | PostgreSQL `ssl=off` upstream, `ssl_min_protocol_version=TLSv1.2`, `password_encryption=scram-sha-256`. Require SCRAM over `hostssl` for remote DB access and configure SQLx `sslmode=verify-full` with an approved CA and matching certificate identity. Change existing MD5 verifiers by rotating the role password before enforcing SCRAM. Azami's URL without an explicit mode may use SQLx `prefer` and fall back to plaintext. | Neither an HTTPS Azami API nor upgrading PostgreSQL authenticates the DB peer. Account for certificate rotation and apply least privilege. SQLx 0.9.1 sends protocol 3.0 and uses SCRAM-SHA-256 without channel binding in its source. Do not infer PostgreSQL 18 protocol 3.2 cancellation key or libpq features from a server upgrade. [Authentication](https://www.postgresql.org/docs/19/auth-password.html) · [TLS](https://www.postgresql.org/docs/19/runtime-config-connection.html#RUNTIME-CONFIG-CONNECTION-SSL) · [SQLx startup](https://github.com/transact-rs/sqlx/blob/v0.9.1/sqlx-postgres/src/message/startup.rs) · [SQLx SCRAM](https://github.com/transact-rs/sqlx/blob/v0.9.1/sqlx-postgres/src/connection/sasl.rs) · [18 protocol changes](https://www.postgresql.org/docs/18/release-18.html) |
| Storage and WAL | `fsync`, `full_page_writes` and `synchronous_commit` default on. Keep those Ledger durability guarantees. `wal_compression` defaults off. It compresses full-page images and PG19 changes how `on` chooses a codec. Consider it only with evidence that full-page-image bytes dominate, then compare CPU and recovery cost. Keep `io_method=worker` and defaults min 2, max 8 unless storage pressure justifies tuning. | An `io_uring` build and suitable Linux environment are required for that alternative. Remote storage limits and extra background work can dominate. Do not disable synchronous durability to hide commit cost. [WAL](https://www.postgresql.org/docs/19/runtime-config-wal.html) · [I/O settings](https://www.postgresql.org/docs/19/runtime-config-resource.html) |
| Integrity and backup maintenance | Run checksum verification offline on a rehearsed copy, use `pg_amcheck`/`amcheck` for heap and B-tree structural checks, and verify a restore through Azami's normal guarded startup. The tool is optional. No scheduled check is enabled by default. `pg_verifybackup` also checks eligible physical backups against their manifest. | A full scan consumes I/O, deeper checks take stronger locks, and passing them cannot prove Ledger semantic integrity. The disposable positive test returned zero heap issues and no B-tree error. No corruption was induced. [pg_checksums](https://www.postgresql.org/docs/19/app-pgchecksums.html) · [pg_amcheck](https://www.postgresql.org/docs/19/app-pgamcheck.html) · [pg_verifybackup](https://www.postgresql.org/docs/19/app-pgverifybackup.html) |

## C. Small code or schema candidates

| Candidate and estimate | Fit, guard and SQLite treatment | Official source |
| --- | --- | --- |
| Combine the recorded and legacy Command range lookups in [ledger.rs:2419–2455](../../packages/storage/src/ledger.rs#L2419), roughly 25–40 Rust/SQL lines plus tests | One SQL exchange instead of two when the modern row is absent. Prefer the modern Command result and expose up to two legacy rows only if it is absent so the existing conflict detection survives. The same SQL can serve SQLite and PostgreSQL. The modern hit path already uses one query. Measure misses and modern-hit regression first. | [Conditional query composition](https://www.postgresql.org/docs/19/queries-union.html) · [Subquery expressions](https://www.postgresql.org/docs/19/functions-subquery.html) |
| Consider a recovery candidate index for [ledger.rs:1698–1706](../../packages/storage/src/ledger.rs#L1698), 1–3 migration lines per selected backend plus tests | Evaluate `(node_id, event_type, sequence)` where many unrelated Teams advance the watermark and the node/type predicate is sparse. This saves candidate scanning only, with added write/WAL/index cost under the single writer. Full history must still be read once for each applicable Team. Use a migration after the [Ledger baseline](../../packages/storage/migrations/postgres/0001_v003_baseline.sql#L29). Mirror the ordinary composite index in SQLite only if its own plans improve. No benchmark was run for this candidate. | [Multicolumn indexes](https://www.postgresql.org/docs/19/indexes-multicolumn.html) · [Indexes and writes](https://www.postgresql.org/docs/19/indexes-intro.html) |
| **19+** `ON CONFLICT DO SELECT ... RETURNING` | Useful when one statement must truly insert or return an existing row. The [Message preparation lookup](../../packages/storage/src/ledger/messages.rs#L440) distinguishes open preparation, recorded Message, quota, expiry and pinned intent under the writer fence. Substituting a single upsert there would not replace those checks. No safe few-line use found. If a separately verified candidate emerges, SQLite needs its existing read/insert behavior, with equivalent outcome and retry tests. | [INSERT reference](https://www.postgresql.org/docs/19/sql-insert.html) · [19 release notes](https://www.postgresql.org/docs/19/release-19.html) |

## D. Features without a current payoff

| Feature | Why it does not help this workload today | Official source |
| --- | --- | --- |
| **19+** targeted `NOTIFY` wakeups | Useful for a database with actual listeners. Azami wakes Workers and Task waits within the Server. Introducing database notifications would add a dedicated listening session, reconnect/reconciliation and SQLite divergence. `NOTIFY` is commit-delivered, can fold duplicate events within a transaction, and is visible to database users. Treat it only as a wake hint if a future multi-Server design needs it. | [19 performance](https://www.postgresql.org/docs/19/release-19.html) · [LISTEN](https://www.postgresql.org/docs/19/sql-listen.html) · [NOTIFY](https://www.postgresql.org/docs/19/sql-notify.html) |
| **19+** Concurrent `REPACK` | Reclaims or reorganizes measured bloat, with an operational rewrite cost. The main Event table is append-heavy. Message body expiry and short-lived preparations are more plausible bloat sources. First inspect dead tuples, table and index size, and ordinary VACUUM health. Concurrent mode still has lock phases, index requirements, and disk/WAL demand. | [REPACK](https://www.postgresql.org/docs/19/sql-repack.html) · [Routine vacuum](https://www.postgresql.org/docs/19/routine-vacuuming.html) |
| **19+** `pg_plan_advice` / `pg_stash_advice`, parallel autovacuum, and PG18 GIN parallel builds | No measured persistent plan regression requiring plan pinning, no Azami GIN index, and no evidence vacuum throughput limits the hot path. Pinning plans can age badly as Team sizes vary. Parallel autovacuum needs explicit capacity and can compete with foreground I/O. | [19 release notes](https://www.postgresql.org/docs/19/release-19.html) · [18 release notes](https://www.postgresql.org/docs/18/release-18.html) · [pg_plan_advice](https://www.postgresql.org/docs/19/pgplanadvice.html) |
| **19+** standby `WAIT`, logical replication improvements, TLS SNI config and OAuth | Azami uses a direct pool against one writable DB and does not route reads to standbys. Replication and multi-cert host routing are deployment needs, separate from this hot path. PostgreSQL 18/19 OAuth requires a compatible client and validator. No use by this SQLx path was verified. | [19 release notes](https://www.postgresql.org/docs/19/release-19.html) · [Standby WAIT](https://www.postgresql.org/docs/19/sql-wait.html) · [OAuth](https://www.postgresql.org/docs/19/auth-oauth.html) |

## Upgrade and default changes

No incompatibility was found in the audited Azami schema and SQL that
makes PostgreSQL 19 fail on its documented setup. This is a static result
plus a 19.0 fixture, without a full application or 17-to-19 upgrade run.

- **Authentication and strings.** PG18 deprecates MD5 verifiers. PG19
  warns on successful MD5 authentication, drops RADIUS and forces
  `standard_conforming_strings=on`. Current Azami binds parameters and
  does not turn that setting off. Check inherited HBA policy and create
  fresh dumps with PG19 tools if the old deployment used escaped-string
  compatibility. [18 migration notes](https://www.postgresql.org/docs/18/release-18.html) ·
  [19 migration notes](https://www.postgresql.org/docs/19/release-19.html)
- **Configuration and dashboards.** Remove retired `io_workers` overrides
  when moving from 18. PG19 disables JIT by default and doubles the
  default `max_locks_per_transaction` from 64 to 128 to compensate for
  changed allocation. An explicit legacy value does not inherit that
  correction. Neither is a reason to increase Azami writer concurrency.
  Audit waits using new Buffer event names and 18's WAL statistics
  relocation. `log_autovacuum_min_duration` covers vacuum only in 19.
  Check managed service settings separately. [19 migration notes and monitoring](https://www.postgresql.org/docs/19/release-19.html) ·
  [18 monitoring](https://www.postgresql.org/docs/18/release-18.html)
- **DDL and values.** No affected RADIUS config, FDW, inet/cidr GiST
  operator class, full-text or trigram index, or `json_array()` usage was
  found in Azami migrations. Check shared databases for those objects,
  collation changes and encoding restrictions before upgrading. PG18
  changes explicit `RESTRICT` FK violation SQLSTATE. The Ledger schema does not
  specify `ON DELETE RESTRICT`. [18 migration notes](https://www.postgresql.org/docs/18/release-18.html) ·
  [19 migration notes](https://www.postgresql.org/docs/19/release-19.html)
- **Rehearse major upgrades as a database operation.** Take and verify a
  consistent backup, then use dump/restore or check supported binaries,
  extensions, collations and matching checksum settings with
  `pg_upgrade --check` on a copy. Rehearse with writes drained and keep
  the old cluster or independently restorable backup for rollback. Avoid
  treating a linked old cluster as rollback after the new cluster writes.
  Rebuild missing statistics as directed by the tool, run integrity
  checks, and verify Azami startup, a Team snapshot, a durable report and
  Worker reconnection against the restored database. Azami's Ledger
  migration and compatibility guard are separate from PostgreSQL major
  upgrade. No production check or migration was performed.
  [Upgrading](https://www.postgresql.org/docs/19/upgrading.html) ·
  [pg_upgrade](https://www.postgresql.org/docs/19/pgupgrade.html) ·
  [Azami operations](../operations/server.md)

## Recommendations

1. Keep PG19 defaults for TOAST and eligible async reads. Avoid a codec
   override, mass table rewrite, or new index on the basis of the
   synthetic gain. Compare residual Team replay and exchange counts at
   the existing CLI entry points before optimizing SQL.
2. During a slowdown, start with the advisory-wait delta and live blockers,
   then use scoped statement and I/O statistics to separate time spent in
   database execution from queuing, SQLx exchanges and Rust replay. This
   requires no product code change. [Measured evidence and limits](../experiments/storage/postgresql-19-fit.md)
3. Verify remote SCRAM and certificate validation during deployment, and
   rehearse a backup restore or major-version cutover on an isolated copy
   with physical integrity and Ledger startup checks. Keep durable
   commits and the existing writer order.
