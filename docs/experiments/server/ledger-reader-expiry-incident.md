+++
date = "2026-12-14"
topic = "server"
trial_kind = "diagnosis"
title = "Diagnose reader expiry after slow SQL"
status = "On hold"
experiment = "Inspect the restricted incident and baseline SQL logs and trace the renewal deadline."
result = "One observed drain-to-listening interval of 10.498 s and a preceding 19.984 s COMMIT warning; no comparable sample cohorts."
reason = "The logs leave transaction attribution and the reported container exit unverified."
revisit_when = "If expiry recurs, correlate renewal stage and recorded termination with same-workload write counts and host observations before comparing builds."
anchor = "preregistration"
+++

# Slow COMMIT and ledger-reader expiry — read-only investigation

**Date:** 2026-12-14. **Researcher:** member-1.

**Follow-up:** The safety shutdown remains in place. The need review chose clearer output, which was subsequently implemented.

## Preregistration

This retrospective diagnosis had no preregistration or matched workload. The
target was reader renewal and shutdown (`packages/storage/src/ledger/event_registry.rs:213`
and `apps/server/src/lib.rs:584` at the research base).

## Conditions

The supplied logs describe an incident build and v0.0.2. No machine
conditions recorded. The warning threshold and different coverage prevent
a rate comparison. Machine dependence is undetermined. Original logs are
restricted; maintainers can identify them using the SHA-256 values below.

## Results

## Scope and evidence

Inspected production revision `be4bf337` against `v0.0.2`; research checkout
`cb0297c` equals the locally recorded `origin/develop` (no fetch). Relevant
server/storage files are identical between production and this checkout;
CLI exit-path claims below were also checked directly with `git show be4bf337`.
Inputs: `the restricted development-server log` (53 lines) and
`the restricted v0.0.2 server log` (6 lines). No services, DB, containers, user settings,
or source code were changed. No tests, benchmark, or DB query was run.
This is an incident inspection, not a comparative performance trial.

SHA-256 of supplied inputs:

- dev: `6e6a7c3399aa7ad508362e7dbf630ec7fa38e00617e665f029b58103e933ac1c`
- v0.0.2: `32b91592c5d349cdee8ac37d9c9ee3543b72b78dde8e404479881769e83556de`

## 1. What the logs establish

Times below are JST (input timestamps are UTC).

| Observation | Supplied dev log | Supplied v0.0.2 log |
| --- | --- | --- |
| SQL warnings over 1 second | 23: 15 COMMIT, 8 advisory-lock waits | 2: 1 COMMIT, 1 advisory-lock wait |
| Slow COMMIT range | 1.005–19.984 seconds | 2.289 seconds |
| Slow advisory-lock range | 1.998–9.260 seconds | 2.147 seconds |
| Coverage visible in file | 15:16:35 startup to 16:14:26, including restart | 13:47:27 warnings and 15:16:31 shutdown; no startup marker |

The development-build total includes warnings **after** the incident. Before the fatal error,
there are 15 SQL warnings: 11 COMMIT and 4 lock waits. These are not 23 distinct
incidents or a count of writes: a slow holder and its waiting transactions can
produce several warnings for one stall. Fast queries/transaction counts, bytes,
WAL volume and operation identities are absent. The claimed 1.5-day baseline
coverage cannot be independently established from the six supplied lines.

Incident sequence:

- 16:09:40.549: advisory wait logged at 2.001 s; report cleanup deadline reached.
- 16:09:45.090834: COMMIT warning, elapsed 19.983643 s. Its approximate operation
  start was 16:09:25.107; no transaction/operation ID identifies its owner.
- 16:09:45.090941: draining starts, roughly 0.1 ms after that warning.
- 16:09:46.443: `there is no transaction in progress` and a 4.150 s lock warning.
- 16:09:46.785: reader retired, then error `The server's ledger reader lease expired`
  and the CLI `server_failed` diagnostic.
- 16:09:55.589: listening again; Worker connected at 16:09:57.287.

The error-to-listening interval is 8.804 s; drain-to-listening is 10.498 s.
These logs establish recovery timing, not Docker's exact configured delay.
They do not contain Worker disconnect timestamps sufficient to verify the two
reported 12-second gaps (15:41 and 16:09). Sparse `worker_connected` events also
occur before the shutdown; reconnects alone do not identify their cause.

## 2. Has Azami increased database work?

**Verified code comparison:** `apps/server/src/lib.rs`, storage
`ledger/event_registry.rs`, `ledger/report_content.rs`, `postgres.rs`, and
`workers.rs` have no diff between v0.0.2 and be4bf337 in these mechanisms.

- Reader renewal already sleeps 10 seconds **after each completed renewal**
  (`apps/server/src/lib.rs:189`); each renewal takes a ledger-write transaction,
  updates expiry, activates eligible Event codecs and commits
  (`packages/storage/src/ledger/event_registry.rs:225`).
- Cleanup already runs after a 60-second sleep with a 2-second budget
  (`apps/server/src/lib.rs:47`, `:204`). Even a no-row purge takes the shared
  writer lock, executes DELETE and commits (`packages/storage/src/ledger/report_content.rs:157`).
  Cleanup timeouts occur at 15:52:38, 16:09:40 and 16:13:57; they prove failure
  to finish within budget, not that deletion volume caused the stall.
- Heartbeats and pane observations authenticate with a DB SELECT, then update
  the in-memory connection/observation registry (`apps/server/src/workers.rs:656`,
  `:818`; `packages/storage/src/workers.rs:10`, `:181`). They do not persist a
  ledger Event per heartbeat/pane. Their relevant handler behavior and Worker
  heartbeat scheduling did not change in the compared revisions.
- **New:** `member current` calls `discover_member_seats`, which takes the global
  ledger **writer** lock despite being a logical read. It selects all Run IDs,
  reads/replays their histories, checks bindings, then commits; it writes no
  Event or credential (`packages/storage/src/ledger.rs:802`). More calls or
  longer histories can increase lock occupancy and transaction work. The logs
  do not establish its invocation frequency or involvement in this incident.
- **New workload path:** task wait repeatedly reads reports and checks binding,
  with a cached report reader (`apps/azami/src/main.rs`, `run_task_wait`;
  `apps/cli/src/task_wait.rs:163`). Polling can add reads/transaction endings;
  it does not itself append progress. More Tasks, reports, deliveries, growing
  history or clients could increase existing write paths. None is quantified
  by these warning-only logs. The terminology cutover alone is not evidence of
  larger persisted payloads or more periodic writes.

Thus increased tail latency is observed; increased write count/bytes is not
established. There is a concrete new lock-taking read to measure, rather than
proof that every observation now writes more data.

## 3. How a 20-second COMMIT can exhaust a 30-second lease

`LEASE` is 30 seconds (`ledger/event_registry.rs:17`). The local deadline is
anchored to renewal **request start**, not successful completion (`:202–221`);
the loop waits another 10 seconds after success. A previous renewal taking d
seconds leaves roughly `20 - d` seconds for the next renewal, before pool wait,
lock wait, SQL, activation and COMMIT are counted. A near-20-second COMMIT plus
any prior latency can therefore expire the lease without exceeding 30 seconds
in one logged statement. A slow previous renewal can exhaust the next window
even if the next transaction has not reached COMMIT yet.

Renewal uses the same transaction-scoped advisory key `(1096433997, 1)` as other
ledger writes (`packages/storage/src/ledger.rs:116`; `postgres.rs:288`). It has
no independent lock-free DB renewal route. Other lock holders can delay it;
its own COMMIT must finish before the local deadline is extended. Pool waits
also consume that budget. Database expiry is calculated after lock acquisition,
while the local deadline is conservative from request start.

This is asynchronous waiting, not evidence that COMMIT blocks the entire Tokio
runtime: listener, cleanup and renewal futures are selected concurrently
(`apps/server/src/lib.rs:580`). They still contend for the DB/lock, and the renewal
loop cannot start another renewal while its current one is awaiting COMMIT.
Expired reader admission intentionally stops serving rather than risk reading
incompatible Events (`event_registry.rs:203`; `apps/server/src/lib.rs:588`).
That availability dependency predates this release.

**Not established:** which transaction owned the 19.984 s COMMIT, when the last
renewal started/succeeded, and whether it was cancelled or completed. A slow SQL
warning is elapsed-time evidence, not a durable-commit acknowledgment. Near-
simultaneous warning/drain is consistent with renewal timeout/cancellation but
does not prove it. The later no-transaction warning is compatible with cleanup
of cancelled work; it does not by itself establish corruption or lost data.

## 4. Fatal exit and container status

The source does **not** intentionally turn this error into successful exit:
renewal failure becomes `signal_result`, draining/retirement occurs, and that
error is returned (`apps/server/src/lib.rs:588–642`). At be4bf337, server startup
maps it through `log_server_failure` (`apps/azami/src/main.rs:270`, `:1168`),
`Failure::ServerFailed` has exit 1 (`apps/cli/src/failure.rs:262`), and main returns
`ExitCode::from(report.exit_code)` (`apps/azami/src/main.rs:197`). The supplied
fatal diagnostic matches this path. This is source reasoning, not an executed
fault-injection test.

The reported container exit 0 is inconsistent with that path and is not proven
by either supplied log. The repository Dockerfile uses exec-form ENTRYPOINT
and CMD (`apps/azami/Dockerfile`, final two lines); repository Compose uses
`restart: unless-stopped` (`deploy/compose.yaml:3`). Actual deployment overrides
are unknown. An already restarted container's current state is not necessarily
the previous process's termination evidence. Ask the container operator for
historical die/start events, container/image IDs/digests, actual Entrypoint/Cmd,
restart policy/count, exit signal/code and OOM state at that time. A shell or
supervisor can mask a child exit. An on-failure-only policy would not restart
an actual successful exit; keep this discrepancy open, not classified as correct.

## 5. Evidence needed to separate infrastructure delay from Azami coupling

Request observations from the DB owner; do not change their DB or settings:

- At the above UTC/JST windows: PostgreSQL activity/wait events, transaction age,
  blocker/blocked PIDs and application/connection attribution. Separate waiting
  on Azami's advisory key from WAL/fsync, synchronous replication, storage I/O,
  CPU scheduling or network response delays. COMMIT client elapsed includes
  server work and network delay; it is not a direct disk measurement.
- Existing DB/host monitoring: WAL write/sync latency, checkpoints, replication
  waits, storage latency/queue depth, CPU/memory pressure and competing workloads.
  Compare other applications/DBs at the same time, not just daily averages.
- Operation-normalized load: connection/pool utilization, transactions, modified
  rows/WAL bytes and query counts for both versions over comparable intervals.
  Count discovery, report polling and lifecycle operations separately. Growing
  history, Worker count and different demand confound a version-only comparison.
- Azami-side evidence, if subsequently authorized: renewal start/end/deadline,
  pool acquisition, advisory acquisition and COMMIT durations correlated to
  operation type without bodies/tokens; previous container termination evidence;
  matching Worker disconnect/reconnect logs. Present INFO logs omit successful
  renewal durations (logged at DEBUG), so this incident cannot reconstruct them.

Slow DB/network commit acknowledgments and Azami's shared-lock/lease coupling
can both contribute. Evidence of slow COMMIT in unrelated workloads would favor
an infrastructure component; renewal consistently queued behind a particular
Azami operation would identify application contention. Neither excludes the
other. No fix, lease extension, lock change or deployment action is proposed or
performed by this investigation.

## Corroborating source investigation

**Date:** 2026-12-14. **Researcher:** not identified in the source.

Research only, 2026-12-14; no design or recommendation. Source: `fc1c309`, equal to locally recorded `origin/develop` when inspected; no fetch. Incident build: `be4bf337`. Compared relevant code: renewal/shutdown behavior is unchanged; current registry adds Event kinds/tests and CLI failure handling has other additions. References below use `fc1c309`. Inputs: member-1’s incident investigation above and the restricted 53-line server log extract (SHA-256 `6e6a7c3399aa7ad508362e7dbf630ec7fa38e00617e665f029b58103e933ac1c`). No new performance trial was conducted.

## Facts: incident and current implementation

- **Recorded observation, not a reproduction:** the log contains 15 slow COMMIT warnings and 8 advisory-lock warnings, one reader-expiry shutdown, and subsequent startup. At 16:09:45.090834 JST it records a 19.983643-second COMMIT; draining begins at 16:09:45.090941, retirement/error at about 16:09:46.785, and listening resumes at 16:09:55.589 (10.498 seconds after drain, 8.804 after the error). The file covers approximately 15:16–16:14; warnings are not distinct outages or transaction counts. Disk overheating/storage slowdown is supplied incident context, not independently established by these logs. There is no transaction attribution, successful-renewal timeline, host telemetry, or process exit-status record.
- **(1) Renewal waits for COMMIT.** The lease is 30 seconds; the loop sleeps 10 seconds after each completed renewal (`packages/storage/src/ledger/event_registry.rs:15,196`; `apps/server/src/lib.rs:190`). Renewal obtains the shared ledger write transaction, updates DB expiry, reevaluates codec activation, and awaits commit before extending its local deadline (`event_registry.rs:213–267`; `packages/storage/src/ledger.rs:68`). PostgreSQL writers use the same transaction advisory lock (`packages/storage/src/postgres.rs:288`). Another writer can delay renewal; a renewal's own slow COMMIT also prevents completion. Local expiry is anchored to request start, not completion. Approximately `20 - previous renewal duration` seconds remain for the next renewal after its sleep, including pool/lock/SQL/COMMIT waits. This is async waiting, not evidence of a blocked Tokio runtime (`apps/server/src/lib.rs:590`).
- **(2) Safety boundary versus waiting.** Before local expiry, renewal already waits within the remaining budget. `/readyz` can fail on a slow probe and later recover while the lease remains valid; this alone does not terminate the server (`apps/server/src/lib.rs:254–290`). At expiry, new guarded API requests receive 503 (`:179–187`). Renewal failure triggers draining, retirement and error return (`:584–647`); even an earlier DB error follows that shutdown path. There is no same-process expired-reader recovery loop. Lease interval/length are constants, not the configurable Worker or Delivery-input leases.
- **(3) Exit classification.** Current code propagates the renewal error into `Failure::ServerFailed`, diagnostic `server_failed`, exit **1**, with generic server-help guidance (`apps/azami/src/main.rs:1423–1444,197`; `apps/cli/src/failure.rs:339`). Member-1's incident-build source trace agrees. It distinguishes failure from success but not reader expiry from other server failures. An actual container exit 0 remains unverified. Repository Docker uses exec-form entrypoint and `restart: unless-stopped`; neither the actual deployed override nor its previous termination status was inspected.
- **(4) Mixed-reader protection.** Activation removes expired reader rows and enables only Event versions supported by every remaining reader; activations are monotonic (`event_registry.rs:400–438`). Fresh registration checks all already-active versions before admission (`:304–349`). An expired old reader cannot renew its old registration and must not resume assuming its previous codecs remain sufficient. The existing activation test covers old-reader expiry, rejection after activation, and compatible readmission (`:857–905`); inspected, **not executed**.

## Inferences, limits, and affected users

A delayed commit can exhaust renewal time without any individual statement exceeding 30 seconds. The observed warning/drain proximity fits that mechanism but does not identify the slow transaction. A compatible server could in principle remain alive without serving ledger work while waiting for verified admission; compatibility requires suspending unsafe access, not inherently OS-process termination. This is a distinction in requirements, **not a proposed recovery design**. After expiry, “the disk recovered” or “no upgrade was observed” is insufficient authority to resume: a newer peer may already have activated unreadable Events. Readmission and coverage of in-flight requests/Worker streams would need evidence before any claim of safe in-process recovery. Current code supplies restart-time readmission, not that behavior.

Coordinators, Members awaiting commands/reports, and operators diagnosing reconnects experience interrupted service. This sample establishes one outage, not a rate; total requests, complete observation time, and recurrence under comparable load are unknown. Without a change, the shared-lock/deadline coupling and restart interruption remain. Restart can recover a compatible deployment after transient delay; sustained storage trouble or an incompatible older binary can prevent recovery. Nothing here establishes data loss or a need to recreate Tasks.

## Existing paths without a new feature

Current operations documentation already describes `azami server check-ready --config server.toml`, independent `/livez`, log inspection, recovery after DB access returns, and checking Worker observations after replacement (`docs/operations/server.md:80–99`). Existing restart policy can restore service without a per-upgrade manual lease override. Documenting the expiry diagnostic, generic exit 1, and uncertain COMMIT outcomes can reduce confusion, but cannot remove the deadline coupling. Existing DB monitoring and historical container die/start evidence could distinguish thermal I/O delay, lock contention, and masked child exit; none was requested from another person or queried live. Do not treat a missing commit response as permission to repeat a mutation with a new command ID.

External facts: PostgreSQL transaction advisory locks release at transaction end, so sharing the key couples waiters to transaction completion ([official locking documentation](https://www.postgresql.org/docs/current/explicit-locking.html#ADVISORY-LOCKS)). Docker's `on-failure` depends on nonzero exit, whereas `unless-stopped` supports automatic restart; its documented “10 seconds” is a successful-start monitoring condition, not proof of this incident's fixed restart delay ([official restart policy](https://docs.docker.com/engine/containers/start-containers-automatically/)). Only public generic URLs were sent externally.

Executed: local Git/source/document inspection, supplied-log count/hash extraction, own inbox, public-source reading. Initial strict JSONL parsing failed on three non-JSON diagnostic lines (35–37); corrected extraction retained their exclusion explicitly. Not executed: automated tests, workspace/OpenSpec checks, fault injection, benchmarks, DB queries, container/service inspection or live configuration changes. Only this uncommitted file was written; no CLI/docs edits, commit, push, implementation, or selected solution.

## Decision

On hold as a performance comparison. Diagnostics shipped separately.

## Revisit conditions

If expiry recurs, correlate renewal stage and recorded termination with same-workload write counts and host observations before comparing builds.
