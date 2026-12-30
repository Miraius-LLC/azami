+++
date = "2026-12-28"
topic = "cli"
trial_kind = "diagnosis"
title = "Locate intermittent Member entry deadlines"
status = "On hold"
reason = "Connection logs did not show the known observation-reply disconnect signature. The live timing samples cannot identify the stalled phase."
revisit_when = "Capture the same read on the installed client or a matching isolated build, with correlated local observation, Prepare, recheck, Execute, and Server pool timing through a slow or failed sample."
+++

# Intermittent Member entry deadlines

## Preregistration

Review four reported command incidents against existing Worker lifecycle
and heavy-check logs. Use the installed CLI to time `azami member show --json`
on the existing seat. Run at most 30 invocations in each starting state,
with four seconds between the previous exit and the next attempt. Sample a
tracked running check and an empty check queue when each becomes available.
Record one-minute host load at both endpoints. Retain calls spanning a
state change separately. Report successes, failures, median, nearest-rank
p95 and p99, and maximum. Set an eleven-minute observation limit. Preserve
the existing deployment, its configuration and its connection state.
No controlled load treatment, alternating A/A, or candidate A/B was planned.

The earlier [phase study](../member-show-phases.md) measured user-space,
local socket, transport, and Server work with a separate instrumented
binary. This investigation uses existing logs and whole-invocation timing
on the regular binary. Its measurements can confirm a reproduced deadline
or describe the observed latency distribution.

## Conditions

The macOS ARM64 client had ten logical CPUs. The CLI and the running Worker
child both identified revision `2a69f579c10719b6ab171dbd91291527d8d2aeea`
and had executable SHA-256
`497c9d7f3ae9cc4e07f385239fdf3304f1509875055daf20e057b1ba001711a8`.
The two cohorts ran against the same existing seat and remote Server.
A busy sample has a tracked check before and after the command. An empty
queue means no tracked active or waiting check. Other host and Server load
can vary independently. The Worker was already running and the CLI started
a separate process for each call. Time is from the system timer at
centisecond resolution. Record payloads and account identifiers were
discarded. No Server or Worker instrumentation was enabled.

### Request boundary at the installed revision

- `apps/azami/src/formation_entry.rs:160–175` pins the local binding.
  On the terminal-adapter route, `apps/azami/src/main.rs:3316–3339`
  retries local target resolution within the invocation budget.
  `apps/azami/src/composition.rs:251–272` uses the existing Worker Unix
  socket. Each call has a two-second budget for connect, request and reply
  in `apps/worker/src/target_resolution.rs:12,41–65`.
- The managed Worker supervises this lookup through a bounded queue and a
  child relay. The child resolves current terminal evidence and can await
  local adapter qualification. See
  `apps/azami/src/managed_worker.rs:1651–1687,2117–2133,2401–2411` and
  `apps/worker/src/claude/mod.rs:266–299`.
- The CLI creates its own enrolled Worker client and calls
  `WorkerService.PrepareFormationEntry` over the Server connection.
  See `apps/azami/src/main.rs:4498–4511`,
  `apps/azami/src/formation_entry.rs:186–216`, and
  `packages/client/src/formation_entry.rs:130–165`. The Server authenticates,
  reads the current projection and looks up eligible seats in
  `apps/server/src/workers/formation_entry/prepare.rs:146–188,313–358`.
  The exact destination path for a Message can also negotiate capabilities.
- After Prepare, the CLI rechecks the local binding within the shared
  deadline at `apps/azami/src/formation_entry.rs:298–316`. The
  localized seat-verification timeout can cover either local check.
  Explicit JSON diagnostics can include `observation_stage`
  (`apps/cli/src/failure.rs:729–731,1600–1604`). An invocation can spend
  most of the shared budget before it reaches the recheck. The ordinary
  default is ten seconds
  (`apps/azami/src/main.rs:4431–4441`,
  `packages/config/src/resolve.rs:31,139–144`).
- Execute is a separate call. For the measured command it reads Member
  status (`apps/azami/src/formation_entry.rs:2037–2055`). A timed-out write
  Execute can become `client_outcome_unknown`
  (`packages/client/src/formation_entry.rs:586–599,651–666`).
  A later confirmed Ledger record establishes persistence for that write.
  It does not establish the phase that consumed the client's deadline.

## Results

### Existing incident evidence

The local Worker installation started at 05:09:45 local time. The latest
timestamped loss and reconnect before the incidents were at 13:46:24 and
13:46:29, separated by 4.855 seconds. There was no subsequent timestamped
Worker loss, reconnect attempt, or successful reconnect in any of the four
incident windows. The active build continued to log delivery attempts
without timestamps. No per-request observation acceptance or local lookup
timing was logged. A missing reconnect event is weaker than proof that every
observation or heartbeat completed successfully.

| Local time | Reported result | Existing Worker evidence | Client host conditions | Second client CPU from incident notes |
| --- | --- | --- | --- | --- |
| 14:27 | Message write outcome unknown, one record later confirmed | No loss or reconnect entries | Checks were running. The 14:26:02 acquisition sampled load 17.86, then 13.81 at 14:27 | 98–100% around 14:26–14:28 |
| 14:59 | Task close and list hit the seat verification deadline. The next Member show succeeded. | No loss or reconnect entries | A check ran 14:58:13–15:00:17. Load at acquisition was 6.58. The contemporaneous incident note gives about 13 during Clippy. | 80–94% around 14:58–15:00 |
| 15:28 | One Message write expired before the write. Another returned outcome unknown and its record was later confirmed. | No loss or reconnect entries | Load sampled at check acquisition was 34.36 at 15:27:05 and 25.31 at 15:28:55. The incident note gives about 27 around 15:30. | Not measured |
| 15:40 | Task close hit the seat verification deadline, then succeeded on retry. | No loss or reconnect entries | A check acquired the slot at 15:39:39, load 9.91. At 15:40:00 load was 8.86. The next three one-second samples showed 85.45–96.74% active residency on the two efficiency cores and 0.09–52.95% on the performance cores. | Not measured |

The Worker rows use the client host's clock and the reported incident
windows, without joining individual requests. The CPU sample near the
last time is a host snapshot. Check admission load is a one-minute
average at the recorded acquisition instant, which can differ from the
load at the failed command. The incident notes also contain a separate
Member show sample around 14:59–15:01. All 30 passed, with p50 176 ms,
p90 411 ms, and maximum 1,102 ms. That series has no verified idle
cohort and is kept separate from the calls below.

### Same-version read observations

| Check queue | Calls | Failures | p50 / p95 / p99 / maximum (ms) | One-minute load |
| --- | ---: | ---: | ---: | ---: |
| Busy before and after | 30 | 0 | 190 / 620 / 800 / 800 | 9.16–12.26 |
| Empty queue | 0 | Not measured | Not measured | Not measured |

The busy calls ran from 15:33:55 through 15:36:03 local time and
ranged from 80 to 800 ms. No call crossed a queue state boundary.
The queue remained occupied or queued during the eleven-minute
observation window, so the empty-queue comparison is unavailable.
The test did not reach the acquisition load reported for the 15:28 incident
and did not reproduce a deadline. The small-cohort tail is descriptive.
Phase duration is unavailable from the stock CLI, Worker and Server logs.

The [filtered samples and operational extracts](../fixtures/intermittent-entry-deadlines/)
include the invocation timings, lifecycle events, check queue handoffs
and the three short CPU samples. The [manifest](../fixtures/intermittent-entry-deadlines/SHA256SUMS)
verifies the preserved numeric records. The underlying incident notes
and full live service logs remain restricted to maintainers.

### Later incident (2026-12-29)

A longer disruption followed on the same deployment. Between 04:09 and 04:22
local time the Server logged 27 waiting-delivery queries of 1.0–1.6 seconds,
after none in the 15 minutes before 04:00. Between 04:30:30 and 04:31:30 two
`member show` calls took 9.2 and 6.8 seconds. Backups and another guest's CPU
load overlapped the first period. The slow calls came after the backups ended. The calls lack phase
timings, so the cause remains unverified. The
[dispatch comparison](../../server/worker-dispatch-admission.md) measures one
source of such waits in isolation.

## Decision

Keep the CLI incident separate from the known Worker observation-reply
disconnect until a timed request establishes a common wait. At the
installed revision, `ReportObservations` can await direct dispatch before
replying (`apps/server/src/workers.rs:1436–1440,1476–1487`). A fatal
observation reply error ends the Worker connection loop and is logged
(`apps/worker/src/host.rs:264–275`,
`apps/worker/src/connection.rs:714–729,927–932`).
The reply changes at `cebf12ac6`, `81903e1e4`, and `940af183f`
move delivery and observed-rebind dispatch out of that response path.
They do not change the CLI's Unix lookup or recheck budget. Shared
Server scheduling, pool pressure, and Node-specific work can still
affect both requests. The available evidence leaves that indirect link
undetermined.

Queue load and separate CPU snapshots can establish coexistence with
other work. They cannot show the Worker thread's runnable delay at the
failure. The absence of a Worker reconnect event weighs against a detected
connection-loop failure. It does not measure new TLS connections or
the CLI's independent RPC transport. The earlier incident notes report
no logged SQL above one second and no logged lock waits in the first
two windows. Those notes lack per-request and pool acquisition timings.
They report a mean ICMP RTT of 1.9 ms with zero observed loss around
the second incident. Such a sample does not cover all four command
connections or exclude short packet loss.

## Revisit conditions

Capture the original failure's JSON stage and elapsed time, keeping only
error classifications and a short correlation label. Time local socket
enqueue, dispatch, provider reply, and CLI receipt with a monotonic clock.
For the same request, time the subsequent connect and TLS handshake,
Prepare, post-Prepare binding recheck and Execute. On the Server, match
handler receipt and reply to authentication, connection-pool acquisition,
authorization or dispatch gate wait, and SQL execution. To test common
cause, also time overlapping `ReportObservations` replies and compare
the known connection-loss reproduction with the seat-deadline
reproduction on the same fixture before and after the reply change.
