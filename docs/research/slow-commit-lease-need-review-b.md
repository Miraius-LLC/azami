# Slow COMMIT and Ledger reader renewal necessity review

**Decision proposal. Keep the current renewal and fail-closed shutdown.**
A slow COMMIT can already finish within the current lease budget. The
evidence does not justify extending serving authority without a confirmed
renewal or adding same-process recovery now. The maintainer can close
the [TODO](../../TODO.md) with this decision and revisit it if diagnosed
expiry repeatedly interrupts service.

## Verified behavior

- The [incident record](../experiments/server/ledger-reader-expiry-incident.md)
  records one reader-expiry drain and restart, with 10.498 seconds from
  drain to listening and a nearby 19.984-second COMMIT warning. The
  logs do not identify the transaction, prove a disk cause, establish
  the container exit status, or support an incidence rate.
- On `16343da`, the existing 30-second reader lease renews after a
  10-second sleep. Renewal waits within the old local deadline for the
  writer transaction, registration update, Event activation work and
  confirmed transaction finish. It then advances the local deadline
  from the renewal start. The same writer fence serializes renewal and
  Ledger writes. PostgreSQL uses a transaction-scoped advisory lock.
  SQLite uses `BEGIN IMMEDIATE`. A slow command COMMIT can delay renewal
  behind it, while a slow renewal COMMIT can delay acknowledgement of
  the renewal directly. The deadline can also be lost to checkout or
  lock wait. [Registry](../../packages/storage/src/ledger/event_registry.rs#L299),
  [writer transaction](../../packages/storage/src/ledger.rs#L120),
  [PostgreSQL advisory locks](https://www.postgresql.org/docs/current/explicit-locking.html#ADVISORY-LOCKS).
- New guarded requests receive 503 once the local deadline expires.
  Fatal renewal failure leads to bounded drain and attempted retirement.
  Registration on startup checks active Event codecs. A compatible peer
  can remove expired reader rows and activate previously blocked
  versions. Activation persists even after readers retire. Existing
  diagnostics report the renewal stage, elapsed time, starting budget and cleanup
  separately. [Request guard](../../apps/server/src/lib.rs#L180),
  [shutdown](../../apps/server/src/lib.rs#L645),
  [registration and activation](../../packages/storage/src/ledger/event_registry.rs#L453),
  [operations guide](../operations/server.md#check-readiness).

## Safety and availability judgment

The reader lease protects codec compatibility across Servers. Ledger
writer serialization and durable Command ID replay protect the write
itself. Even with a compatible second Server, disappearance of the
first Server or expiry of its reader row gives the caller no outcome
for an in-flight write. The database writer lock can be released when
the transaction ends while its response is still in transit. With
current authority, the same Command ID and original actor, target and
intent can be reconciled against the recorded range under the writer
fence. A fresh ID can instead create another effect where the operation
remains admissible. Preserve the separate Delivery input evidence when
the prompt submission is uncertain. Treat API admission, Ledger commit
and Delivery as separate outcomes.
[Commit boundary](../../packages/storage/src/ledger.rs#L66),
[serialized replay](../../packages/storage/src/ledger.rs#L2302),
[client handling](../../packages/client/src/lib.rs#L1971),
[commit confirmation](https://www.postgresql.org/docs/current/libpq-pipeline-mode.html).

Renewing more often under the same fence could help an intermittent
delay, with more recurring database work. It cannot bypass a COMMIT
or lock stall that outlasts the budget. A longer confirmed lease buys
more time for a transient stall and also keeps a dead or unreachable old
reader in the activation decision longer. Granting a local extension
from a sent or unconfirmed renewal can let a stale Server keep serving
after another Server has activated unreadable Events. Reject that
extension, a separate heartbeat that bypasses writer serialization, and
any retry that reissues the operation with a fresh ID.

Keep the existing readiness, shutdown and documented restart path.
Reopen if the recorded renewal stage and peer evidence show recurrent
expiries with a material service interruption and recoverable DB access.
Separate true transaction delay from delayed acknowledgement and
recovery time before picking a change. Any later case for keeping the
process alive must show how it suspends Ledger use while unverified,
readmits against active codecs, handles already-admitted requests and
Worker streams, and preserves exactly one recorded effect on either side
of a lost COMMIT reply with another eligible Server present. A diagnostic
or performance trial belongs in the preregistered experiment records.

Static review only. No tests, measurements, or service changes.
