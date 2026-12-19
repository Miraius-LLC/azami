# Member observations during provider delays

## Finding

A delayed Herdr snapshot can invalidate the Worker's observation stream
while the CLI can still verify the same local seat. In a loopback
reproduction both `task create` and `task close` returned
`client_unavailable` with reason `member_observation_unavailable`. Both
worked after the stream recovered. The reported production incidents had
the same error, but the error alone does not identify which stage failed.
There is no evidence tying those incidents to a specific snapshot,
heartbeat, or RPC.

## Freshness and scheduling

| Mechanism | Current behavior |
| --- | --- |
| Server seat observation | The Server requires a live Worker connection, current observation continuity, and evidence for the same pane and session. The last report's age is shown as `age_ms`; it does not expire a pane on a timer. A sequence gap or a continuity-loss report invalidates the projection until a snapshot is accepted. A new or expired generation also invalidates it. A different session or a missing pane in a current projection is rejected separately. |
| Worker heartbeat | The default heartbeat period is 5 s and the default Server lease is 20 s. Heartbeats are independent of observation sending. Missed heartbeat ticks use delay rather than catch-up bursts. A live lease alone does not establish current pane evidence. |
| Worker observations | The first report is a snapshot. Subsequent reports follow Herdr events, changes to launch evidence, or reconciliation. In a quiet subscription the next reconciliation is scheduled 5 s after a successful refresh. An unchanged snapshot produces no pane report. There is no periodic per-pane freshness report. |
| Herdr refresh | The Worker has 2 s to obtain a consistent snapshot and uses the remaining part of the same budget to verify Claude panes. Each such pane has up to 225 ms within that budget. A snapshot timeout loses continuity, then the Worker resubscribes with backoff, 100 ms to 2 s by default. An individual unchecked Claude pane can instead lose session evidence while other panes remain current. |
| CLI and Server checks | The CLI reads its local pane first within its command deadline. A provider read failure can produce exit 8 before any RPC. A local wait that exhausts its own deadline produces exit 7. Once local verification passes, the Server checks the Worker projection in Prepare and checks the prepared observation again in Execute. Prepare can retry temporary refusals within the original invocation deadline. A known pre-effect Execute refusal leaves the operation available for retry with the same Command ID. |

Sources at `480a3066`: `apps/server/src/observations.rs:168`, `:281`,
`:329`, `apps/server/src/workers/registry.rs:719`, `:765`,
`apps/server/src/workers/formation_entry.rs:438`, `:640`, `:1737`,
`packages/config/src/worker_deployment.rs:29`, `:44`,
`apps/worker/src/connection.rs:639`, `apps/worker/src/host.rs:110`,
`plugins/herdr/src/observation.rs:27`, `:294`, `:396`, `:449`, `:544`,
`apps/azami/src/main.rs:2275`, and `packages/client/src/formation_entry.rs:269`.

A busy provider can repeatedly miss the snapshot budget while heartbeats
keep the connection alive. The Worker can also miss heartbeats under
scheduling or transport delays and lose the lease. These are separate
failure paths. The reported 20–50 s between attempts does not determine
which path occurred or measure how long recovery took. The
[earlier snapshot trial](../experiments/herdr/observation-snapshot-cadence.md#decision)
qualified a five-second cadence for its quiet 30-pane fixture. It did not
measure contention with active agents.

## Controlled reproduction

On Linux x86-64 at `480a3066`, use the seated
`shared_entry_compat` fixture with a disposable loopback Server, a
foreground Worker, SQLite in a private directory under `/dev/shm`, and
independent fake Herdr sockets for the CLI and Worker. The temporary test
delays `session.snapshot` responses by six seconds on one socket at a
time. It keeps the pane, session, and command IDs the same. Set the
fixture CLI deadline to four seconds. The test injects provider delay and
an EOF; it does not induce machine-wide CPU load or compare throughput.

| Condition | Observed for each of create and close |
| --- | --- |
| CLI snapshot reply delayed beyond the command deadline | Exit 7, `member_verification_timed_out`, zero Server RPCs. |
| CLI snapshot socket closed before its response | Exit 8, `member_observation_unavailable`, zero Server RPCs. |
| Worker snapshot replies delayed beyond its refresh budget, CLI socket healthy | Worker reports a continuity gap and resubscribes. The Server projection loses its binding. Exit 8, `retry_safe: true`, 12 Prepare RPCs and zero Execute RPCs. Ledger history stays unchanged across the two refused commands. |
| Worker replies restored and a current binding confirmed | Exit 0 on the same Command IDs, one Execute each, exactly one IssueTask and one CloseTask in the Ledger. |

With the temporary patch applied, run
`cargo test --locked -p azami --test shared_entry_compat observation_under_load_reproduction -- --exact --nocapture`.
The first execution reproduced both exits and both successful retries.
Its last assertion wrongly expected only one Ledger event per Command ID.
A Task creation also produces Delivery events. After counting the
IssueTask and CloseTask effects specifically, the test passed, 1 passed,
79 filtered out, exit 0. The fixture patch did not change product code
and was removed after the run. Both fixture Server and Worker processes
exited.

The original and corrected fixture patches and logs are in restricted
maintainer evidence `2026-12-19-azami-observation-under-load`. Manifest
SHA-256 `3bc6ce7ae0557dda99c9a6dafddf563acf7dc8f8866fb7fc438f86228ba6d89e`.
The corrected patch SHA-256 is
`8ae693fbc8cd2d502bf915bc0a98f579084f88b9071e17a89b814e11addb5817`.
Project maintainers can provide the originals to authorized readers.

## Smallest change

Keep refusing the command when the current seat cannot be verified.
Extending the lease or treating an older observation as current could
authorize a command from an earlier seat. The fixture does not show that
the snapshot timeout is too short under representative load.

Add one stage to the existing error diagnostic and the corresponding text
for `member_observation_unavailable`: local provider, Server Prepare, or
Server Execute. Give a stage-specific explanation and reuse the
existing next commands. For a local failure, point to the local Herdr
session. For a Server-side refusal, point to Worker observations and say
whether the refusal was before execution. Keep the same error code, retry
semantics, and authority checks. This would identify the failing stage of
the next occurrence. A change to snapshot scheduling would require
evidence showing which part of the provider refresh spent its budget.
