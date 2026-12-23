# Design

## Context

At the incident build, one 19.984-second COMMIT warning appeared just before a reader lease expiry shutdown. The listener reopened roughly 10.5 seconds after draining began. The log lacks transaction attribution and the container's recorded exit status. At the planning base, storage renewal awaits transaction finish under the shared writer lock and current local deadline (`packages/storage/src/ledger/event_registry.rs:213–267`). Finish awaits COMMIT for a successful transaction body and ROLLBACK for a failed body on either backend (`packages/storage/src/ledger.rs:66–74`). The server drains after renewal failure (`apps/server/src/lib.rs:584–647`). The CLI maps the error to generic `server_failed` and exit 1. A displayed container exit 0 is unverified.

## Goals / Non-Goals

**Goals.** Identify the initiating failure even if cleanup fails. Make the evidence for server readiness and Worker reconnection legible through existing surfaces.

**Non-Goals.** Changes to lease duration, the ordinary renewal interval, activation, admission, shutdown timing, restart policy, or Delivery recovery. This proposal makes no claim about thermal, storage, network, or replication root cause.

## Decisions

1. **Carry bounded renewal evidence.** Track the stage of the active attempt across the existing storage boundary: `before_transaction`, `acquire_transaction` (pool and writer lock combined), `update_registration`, `activate_versions`, `commit`, `rollback`, or `unknown`. Record `commit` or `rollback` immediately before the corresponding await in the branch selected by the transaction body outcome. A failed body followed by delayed ROLLBACK reports `rollback` and retains the earlier failure category as secondary evidence when available. Update the stage before each await so the timeout path can report what it last observed. Keep timing monotonic and attach the values to the existing failure path. Emit `ledger_reader_renewal_failed` at error selection before cleanup, with `code`, `stage`, `elapsed_ms`, and `budget_ms` (nullable where unavailable). Use existing timestamp and build context. The two diagnostic codes are `ledger_reader_lease_expired` for expiry and `ledger_reader_renewal_failed` for other renewal errors. The message may say that renewal ran out of time while waiting for the database if a database stage was observed. The `commit` stage identifies the last wait of this renewal. It provides no evidence about another slow SQL statement, COMMIT success, or whether the server received the acknowledgment. Emit no new periodic success logs.
2. **Keep the initiating error through shutdown.** Carry a typed failure to the CLI. Use exit 1 for both fatal renewal codes, preserving supervisor behavior and keeping restart policy separate from the diagnostic. Mark the failed invocation as not automatically retryable and give the existing check-ready command for inspection, with the effective server configuration selector where representable. Record drain and retirement failures separately when renewal initiated shutdown. Preserve clean signal shutdown. Verify the actual child exit status in a disposable fixture and test the exec-form deployment entry point. The runbook distinguishes log diagnostics, the child exit, and the service manager or container's historical termination status. If a supervisor shows 0, check recorded termination and launch evidence before diagnosing any wrapper, signal, or launcher problem. A restarted container's current state is insufficient.
3. **Use the existing bounded readiness exchange.** Add an allowlisted reason header on loopback `/readyz` 503 responses with `ledger_reader_lease_expired`, `ledger_probe_timeout`, `ledger_probe_failed`, or `draining`. Keep the existing starting marker and HTTP statuses. Expiry takes precedence over draining when known. Recheck phase and lease after the query before reporting success. The probe client maps known reasons to the existing `readiness_check_failed` class and exit 4 with an additive `cause`, translated text, and the effective check-ready command. Keep `readiness_starting` and exit 16. Use `listener_unreachable` for transport failure and omit the cause for unknown or absent reason headers. A checked 200 remains success. A replacement's successful check shows it can currently serve the Ledger. Preserve existing listening and build records for incident correlation. Avoid previous-shutdown metadata in the new process or database.
4. **Reuse Worker connection evidence.** Keep `worker status` a local read. It reports local process/provider status and keeps `server_connection: unknown` where it has no live signal. In that case point humans to the existing log commands and explain the relevant structured events in the existing status guidance. `worker_connection_lost` and `worker_reconnected` in Worker logs describe historical transitions. Correlate them to the same Worker process and incident, and check for a later interruption. Preserve the existing foreground stability notice and avoid creating a status file, extra heartbeat, or new network probe solely for this change. Where no managed Worker status exists, use the foreground notice or captured Worker logs. Confirm fresh observations separately if needed for seating. Reconnection alone leaves pending Delivery and task outcomes to their existing evidence paths.

## Operations examples

Run `check-ready` in the target server's loopback environment with its effective configuration and health port. In a container deployment, use the existing in-container readiness procedure in [Check readiness](../../../docs/operations/server.md#check-readiness). Check the running service's configured environment before interpreting a probe failure. `AZAMI_HEALTH_PORT` takes precedence over the file's `health_port` (`apps/server/src/config.rs:157`). For a server using port 17421 through that environment variable and mounting its configuration as shown, the equivalent probe is:

```sh
docker exec -e AZAMI_HEALTH_PORT=17421 CONTAINER_ID \
  azami server check-ready --config /run/azami/server.toml
```

Substitute the target container ID, actual port, and in-container configuration path. The override applies only to the probe process.

For a reported container exit, query the deployment's Docker daemon using the container ID from the incident and a bounded window in the log's time zone:

```sh
docker events --since '2026-12-14T07:09:40Z' --until '2026-12-14T07:10:00Z' \
  --filter type=container --filter container=CONTAINER_ID --filter event=die
```

Match the `die` timestamp to the shutdown and read its `exitCode`. If the event or its exit code is absent, record the container exit as unknown. Docker retains only a bounded set of recent events. The incident's reported exit 0 remains unverified. See [Docker event filters and output](https://docs.docker.com/reference/cli/docker/system/events/).

## Risks / Trade-offs

- A short drain window may close the listener before a reason reaches the probe. The initiating log remains the source for the reason after exit.
- Elapsed client-side wait includes lock, database, and response delays. The stage identifies where the caller was waiting. It cannot resolve an unacknowledged COMMIT or establish a physical cause.
- Older clients ignore added readiness detail, and newer clients handle missing detail without guessing. Output contains no connection strings, credentials, SQL parameters, or user content.

## Migration Plan

Roll out with the ordinary binary upgrade and rollback. Keep existing commands, exit numbers, service policies, and Ledger format. Readiness headers and JSON cause values are additive. Update existing server and Worker operations guidance with both confirmation steps and the limits of each.

## Open Questions

Revisit unattended recovery after operators know how often lease-expiry shutdowns recur and how much service interruption they cause. Count fatal renewal events with an observation interval and correlate them with readiness and Worker recovery. Slow statements alone do not count as shutdowns. Any follow-up must preserve reader compatibility and the stop-admission fence.

## Bounded renewal retry follow-up

Retry pool acquisition timeout, SQLite BUSY, and PostgreSQL lock-not-available
during transaction acquisition. PostgreSQL must acknowledge rollback when
writer lock acquisition fails. Back off briefly within the last confirmed
local deadline and reuse the existing renewal and commit checks. A generic
database error, missing or expired registration, or uncertain transaction
finish retains the existing fatal path. Log the failure category, stage, and a
targeted operator action before shutdown.

## PostgreSQL retirement under writer contention

On clean shutdown the server drains before retiring its reader. The removal
only narrows the set of serving readers. Try the existing PostgreSQL writer
lock in the retirement transaction. If it is available, remove the reader
and reevaluate Event activation together. If it is held, commit only the
removal. Registration and renewal retain the writer lock for activation
and still account for every live reader. SQLite retains its immediate write
transaction.

A failed removal can leave the previous registration live until its last
30-second lease expires. A compatible replacement can register once the
writer is available. An incompatible stale registration can still delay
activation of a new Event version until a later registry operation, and
a deployment that requires confirmed retirement cannot claim a successful
hand-off. No shutdown deadline or compatibility rule changes.
