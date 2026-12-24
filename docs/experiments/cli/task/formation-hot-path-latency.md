+++
[[trials]]
date = "2026-12-15"
topic = "cli"
trial_kind = "latency"
title = "Attribute seated Formation and Message hot-path latency"
status = "On hold"
reason = "The pinned CLI uses 15–20 PostgreSQL exchanges for the scoped Task and Team cases and 33–63 for Message. No optimization was tested."
revisit_when = "Preregister one change at a time. On matched scoped CLI fixtures require the predicted count reduction and a paired wall-time gain larger than A/A variation without changing authority or results."
anchor = "one-successful-invocation"

[[trials]]
date = "2026-12-15"
topic = "cli"
trial_kind = "latency"
title = "Measure Report write to Task wait and body read"
status = "On hold"
reason = "A report written just after a capped poll took about 4.98 seconds from write exit to wait exit. Progress and eight-target first-sweep cases took about 235 milliseconds."
revisit_when = "Use the same writer and wait phases to compare an interval candidate against A/A and count total RPC and SQL work under multiple concurrent waiters."
anchor = "report-written-to-wait-return-and-body-access"

[[trials]]
date = "2026-12-15"
topic = "cli"
trial_kind = "latency"
title = "Keep a pending Task wait open through Server replacement"
status = "Stopped"
reason = "A writer recorded the Result after replacement, but the existing waiter exited with team_actor_required. A fresh Task read recovered the body."
revisit_when = "First reproduce with an already-open reader and previously empty poll; verify authenticated issuer-change requalification and zero lost or duplicate effects before restarting timing."
anchor = "stopped-pending-wait-replacement"
+++

# Formation and Message hot-path latency

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/hot-path-fixture`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture).

The timing instrumentation and the pending-wait replacement setup were outside develop.

A product A/B candidate was Not measured. Timing and queue attribution depend on the machine and workload.

## Preregistration

At baseline `95375abf848914b31fc76d12b16b0d1e5334f091`, locate frequency-dependent cost in seated Task list/read/wait, Message read/write and Team show. No product candidate. Start with the existing PostgreSQL round-trip and cross-Node Message test entry points in `apps/azami/tests/cli_smoke.rs`; use their exact default command arrays, synthetic output markers, one active Team for Task/Team, two for Message, and count the ready first wait page. Record application RPCs, local provider calls and SQL commands/BEGIN/COMMIT first; distinguish SQL exchanges from TCP packets. Also report an empty/watched wait separately from ready, using the prior experiment if current fixture timing would conflate waiting with overhead.

Use a fresh disposable loopback PostgreSQL database per serial fixture. No public endpoints, installed agent sessions, or live ledger. Use test-profile checkout binaries on shared arm64 macOS, 18 logical CPUs, Rust 1.100.1. Verify revisions, hashes, observed load, and SQL guard outcomes. Use a temporary copy with experiment-only boundary markers; track the procedure and sanitized output, with no product changes. Compare same-revision paired runs with alternating fixture order and rank by counts. Aim for one warm-up and three A/A pairs per workload within 20 minutes, retaining all failures or early stops. Time from subprocess launch to exit, entry to parsed runtime, local provider checks, client response waits, SQLx query elapsed totals, and final rendering where the boundaries permit. Scope server instrumentation to foreground RPCs and distinguish authentication from command execution. Unseparated time stays unmeasured. Treat elapsed timings as descriptive on the shared device. Require expected markers, zero unexpected exit codes, and unchanged SQL guard for the instrumented A/A fixture. A future change needs equivalent authorization, exact input and output behavior, no new retries or duplicate writes, and a paired benefit exceeding the measured A/A spread.

For connect/TLS run a separate loopback no-payload HTTP/HTTPS probe with a disposable certificate and validation enabled, alternating order within pairs. Warm once in each arm and collect ten fresh client connections per arm while preserving response code and body. Record TCP connect and TLS handshake separately. This probe cannot attribute TLS time to Azami or to an off-host deployment. Stop if certificate verification, HTTP status or fixture isolation fails.

For delivery, count the sender and recipient CLI calls and separate durable send, offer, native submission and agent attention. Time send start to native endpoint and completion of the exact read in the existing Message fixture, keeping the restart and failed first native attempt visible. The existing fixture does not include a logged-in model or a visible turn. Record those boundaries as unmeasured. Do not infer Task/Message delivery latency or live agent attention from local fixture values.

### Amendment before the second series

The first instrumentation omits Task report rendering and SQL statement class.
Repeat the same three A/A pairs with both markers, preserve the first series
separately, and check the parsed results and exact SQL budgets again.
Classify statements by their first token without recording SQL or arguments.
Report SQLx elapsed including pool/driver waiting where applicable, without
assuming the recorded duration is pure database execution. Keep producer and
consumer timing distinct. The recovery-only Message cohort uses a restart,
one refused native route and an unauthorized reader check before the
authorized read; report all of these as part of that cohort.

### Continuation preregistration: a Report arrives while waiting

Keep the original baseline and experiment. Measure Report write through
detection, wait exit and separate body read first. Use the existing
PostgreSQL smoke fixture and a second temporary source overlay, with no
tracked product changes. Start the writer after an observed idle poll at
a fixed poll number, not after a guessed process warm-up. Use synthetic
short bodies, the real seated CLI, a fresh Task per trial, and exact output
and no-body assertions. Record the first matching server poll, writer exit,
wait exit and read exit from the same machine. Include scoped Result and
Progress with a previously consumed cursor, and an eight-target last-Task
cohort. Advance the phase to the sixth idle poll for the capped single-Task
case. Use three A/A pairs per cohort, alternating cohort order where
practical. Count foreground wait batch requests, inferred SQL exchanges
from the existing statement invariant, and separate write/read invocations.
Accept no optimizations from this baseline. Stop a cohort if the existing
deadline, identity, or body checks fail and preserve the attempt. Consult
existing replacement and two-Node evidence separately; this local fixture
does not measure an off-host waiter or a Server swap.

For a separate replacement cohort, observe an empty first poll, replace the
fixture Server while the same wait invocation remains open, re-enroll
neither Node nor Member, restore the same Worker observation, then write
one Result. Count original and renewed wait preparations in addition to
served batches. Use three alternating A/A pairs against fresh databases
and report from writer exit, with a separate gap from restart request
to accepted observation. Require the same Task, body and original wait
invocation to complete, or keep the failed trace. This is local HTTP.

The first replacement warm-up stopped at the fixture's observer deadline:
the writer acknowledged the Result, but no matching poll was captured.
Before repeating, make the observer distinguish a stopped CLI from a missing
marker without changing the command, timeouts, or fixture condition.

The second replacement warm-up identified CLI exit 6 and
`team_actor_required`. Stop the timing cohort. One diagnostic replay may
capture the exact unary rejection and issuer-header presence, and verify
that a fresh invocation by the same seated caller can read the durable
Report. It may not enable a failed A/A comparison or change product code.

## Conditions

The exact Task/Team inputs, fixture markers and expected statuses are in
[`cli_smoke.rs:5160`](../../../../apps/azami/tests/cli_smoke.rs#L5160): a single active
Team selector by name, an open reported Task, an already-present Result for
wait, and a first page. The same test reruns its many-history and three-active-
Team cohorts for the SQL guard. The table below times only the first cohort.
The Message fixture at [`cli_smoke.rs:5077`](../../../../apps/azami/tests/cli_smoke.rs#L5077)
sends a fixed short body to a second Node by Team name and reads its immutable
ID as the recipient. It restarts the Server after submission and refuses the
first native socket resolution. Task/Team CLI output is JSON; Message output
is the fixture's English terminal text. Comparisons are within a command and
format. Each recorded fixture case includes its original assertions, including
missing/not-authorized responses and exact counts where applicable.

Both series used one local actor thread for the fixture, one disposable
PostgreSQL 19.0 instance per series and fresh databases per trial arm. The test
runtime and CLI processes use real loopback HTTP and a synthetic Herdr Unix
socket. Test-profile binaries, arm64 macOS 27.3, 18 logical CPUs, 64 GiB RAM,
Rust 1.100.1. No affinity or isolated core, no VM provisioned by this trial.
One-minute system load ranged from 27.27 to 37.65 at fixture starts.
Other activity was present and not attributed to individual processes. Each
series completed two fixture warm-ups and three alternating A/A pairs per
workload. There was no optimization build and no product A/B. The HTTP/HTTPS
control uses the same local endpoint logic and Curl HTTP/1.1. It avoids remote
DNS, pooling, or the Azami Rustls client.

The [instrumentation](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/instrument.ts) applies only to a fresh
export of the pinned revision. Compile with
`mise exec -- cargo test --locked -p azami --test cli_smoke --no-run`.
Set `HOT_TEST_BINARY` to Cargo's printed test executable and
`HOT_CLI_BINARY` to the matching `target/debug/azami`. Supply PostgreSQL
server and client binary directories and a new short temporary
`HOT_DATA_DIR` to [run.sh](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/run.sh), under the shared
heavy-check admission tool where available. The first series uses the
instrumentation before the final Task-read render and SQL-kind additions.
[The summarizer](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/summarize.ts) computes the tables from
the recorded boundaries. The [separate connect probe](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/connect.ts)
uses a self-signed temporary certificate and verifies it with Curl's
`--cacert`. The original fixture checks output content with its existing
assertions; new timing markers are kept out of stdout.

## Results

### Report written to wait return and body access

The server does not push Report arrival to `task wait`. The waiting CLI
polls `ExecuteFormationEntry(ReadWaitBatch)` and the server detects a
Report when that request reads the Ledger. There is no separate server
polling interval. The CLI polls immediately, then spaces idle visits at
250, 500, 1,000, 2,000, 4,000 and at most 5,000 ms for one target. Fresh
evidence or unvisited/unread pages reset the delay. Multiple targets
share a five-second idle **sweep** budget (RPC and SQL time excluded);
the per-visit ceiling is `5000 / target_count` ms. Up to eight targets
fit one RPC, with per-Task positions and the existing 1 MiB response
bound. See [poll loop](../../../../apps/azami/src/main.rs#L3180),
[idle intervals](../../../../apps/azami/src/main.rs#L3352), and
[authorization and metadata scan](../../../../packages/application/src/run_reads.rs#L590).

| Step | Current actions and excess work while idle |
| --- | --- |
| Reporter obtains write confirmation | One seated `task write`. Prior SQL guard is 18 exchanges for this explicit shape. The wait test records the server's post-commit return separately from the writer CLI exit. |
| Waiting CLI opens reader | Two RPCs before the first batch, with 11 SQL exchanges (6 Prepare, 5 reader open, the latter inferred by subtracting the batch). The ready-first-page baseline is 3 RPCs and 15 SQL exchanges. |
| Each additional successful poll | One RPC, one local Herdr observation (two socket RPCs in this fixture), one PostgreSQL read transaction with a Worker check and Team-history read (4 exchanges). Match processing is client-side. At the five-second cap this means about 12 RPCs and 48 SQL exchanges per minute per steady single-batch waiter, ignoring execution time. |
| Result / progress returned | Default waits for Result; text may show fresh Progress on stderr while still waiting. `--progress` also returns on fresh Progress. `--after` suppresses consumed Progress for the same actor and retains Result matching. JSON exits with identity, kind and cursor. |
| Body available to the coordinator | Run `task read` for the matched Task and use the returned Report identity to select the entry. Wait gets metadata only. The first nonempty report page uses 2 RPCs and 20 SQL exchanges; later pages may be needed in long histories. Expired text can remain unavailable although the Result still matches. |

Timing uses [the supplemental overlay](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/watch.ts) and
[runner](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/watch-run.sh) with the same disposable DB setup,
test-profile build and public machine role as above. One warm-up and six
measured arms across three A/A pairs **per row**. All completed the expected
Report identity and body checks. One-minute shared load 27.14–28.92.
Writer starts after the specified server poll, near the start of the next
sleep. This deliberately exposes most of that interval and does not estimate
the typical Report arrival phase. Server timestamps mark return from the
report transaction and completed report-page read; CLI timestamps mark exit.
All timestamps use the same host's monotonic clock. RPC counts derive from
observed poll count and one preparation/open pair in the steady fixture.
SQL counts use the already verified four-exchange batch and preceding
11-exchange entry, with no observed renewal in this path.

| Case | Batches / total wait RPC / SQL exchanges | Post-commit → server detects p50 | Writer exit → server detects p50 | Writer exit → wait exit p50 / p95 / p99 | Writer exit → body read exit p50 | A/A max wait delta |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| One Task, Result, after sixth empty poll | 7 / 9 / 39 | 4,975.87 ms | 4,974.15 ms | 4,976.18 / 4,987.80 / 4,987.80 ms | 5,006.39 ms | 11.65 ms |
| One Task, Progress with `--after`, after first poll | 2 / 4 / 19 | 234.08 ms | 232.82 ms | 234.65 / 237.75 / 237.75 ms | 265.62 ms | 1.98 ms |
| Eight Tasks, Result on last Task after first sweep | 2 / 4 / 19 | 235.06 ms | 233.81 ms | 235.48 / 238.16 / 238.16 ms | 267.58 ms | 1.98 ms |

The separate read took about 28–30 ms at p50. The extra idle sleep
dominates these selected arrival phases. Nominal five-second idle cap is
not a deadline for discovery: remote RTT, SQL and provider delays are
additional. [Wait originals](../hot-path-fixture/watch-samples.txt), SHA-256
`1358263cd355869f13ab42e3f2b7707498ea797b90d1e136a4a34608493debd3`.
[The summarizer](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/watch-summary.ts) uses nearest-rank
percentiles. The disposable cluster shut down on completion.

**Separate machines and replacement.** The waiter verifies its own seat
and uses its own client/server connection. The writer's Worker does not
relay the wait or push report changes. The remote cost is one client/server
round trip for each subsequent batch, plus database placement, and the
same polling interval. An independent off-host writer-exit-to-wait sample
was not run here. The [previous direct-TLS replacement evidence](../../server/develop-server-swap-stage-one.md#late-reconnect-and-readiness-gates)
has 13 successful warm wait CLI invocations with an existing Result. In
[the trace](../../server/develop-server-swap-drain-gaps-tls.jsonl),
one invocation started 1.832 ms after the stop signal, ended after the new
Server was ready, and took 654.615 ms. That fixture exercises warm command
entry through replacement, with results already present.

#### Stopped pending wait replacement

A separate local same-binary replacement probe here held an already-open
waiter across the swap after its first empty read. The writer acknowledged
the new Result after replacement. The initial observer timed out without
a matching poll. A diagnostic observer then recorded the waiter exiting
6 / `team_actor_required`. A further diagnostic replay saw
`PermissionDenied` with an original issuer and no recognized issuer in
the rejection, followed by the same exit. A new seated `task read`
returned the retained Report body. The guarded renewal expects
`formation_preparation_rejected` and a changed authenticated issuer
([client classifier](../../../../packages/client/src/formation_entry.rs#L426),
[server rejection](../../../../apps/server/src/workers/formation_entry.rs#L686),
[wait retry](../../../../apps/azami/src/main.rs#L3379)). The observed reply
did not meet that trigger. The probe has no evidence that the placement
changed or the write disappeared. It did not attribute precisely which
wire/handler path lost the expected rejection facts. Stop the timing cohort
and track the failure independently from optimizing the poll interval.

| Stopped replacement original | Outcome | SHA-256 |
| --- | --- | --- |
| [First warm-up](../hot-path-fixture/watch-swap-stopped.txt) | Observer waited 12 seconds for a matching poll, then stopped. | `65882be6e36e8d248c26df19dd567871e29a332223cf11ed2c4a19ebe91b1cb1` |
| [Early exit captured](../hot-path-fixture/watch-swap-exit.txt) | CLI exit 6 before a match. | `21f1aece5e4eaed0eca9671bcc2d4607b6b886d543db43fe83339f6f18559313` |
| [Unary diagnostic](../hot-path-fixture/watch-swap-wire.txt) | Unexpected refusal, no issuer header recognized, fresh read succeeded. | `5004f7b2b630caf303cb97c02028683bfe54f84c4199a02ec9dc3bc3f78599da` |

These are three warm-up/diagnostic attempts, zero completed timing pairs.
Load was 24.38–31.13. The same runner is used with
`HOT_WATCH_COHORT=swap` and the overlay's `--replacement` flag; the third
adds `--wire`. Measurement still uses loopback HTTP, abrupt fixture
replacement and a reconnected Worker with unchanged pane identity. It
cannot establish the failure rate under a graceful deployed swap. All
three disposable DBs were stopped.

### From send to the recipient window

| Path | User/agent CLI through the notice | Through reading the body |
| --- | --- | --- |
| Task | One `task create`; zero additional CLI commands for automatic Delivery. | Still one if the recipient uses the Task text already present in the Delivery. Reading persisted reports is a separate `task read` if needed. |
| Team Message | One `message write`; zero additional CLI commands for automatic notice when eligible. Discovering an unknown Team can add one `team list`. | Two total on the normal path: the sender's write and the recipient's scoped `message read MESSAGE_ID --team=TEAM_ID` printed in the notice. If no notice arrives, the recipient can use `message read` to list and read the inbox page. |

The Task can be dispatched to the live stream after commit
([`run_commands.rs:808`](../../../../apps/server/src/run_commands.rs#L808)).
Message submission commits its notice with the body; the Worker gets a
body-free ID from the independent periodic scan
([`messages.rs:6`](../../../../apps/server/src/workers/registry/messages.rs#L6),
[`delivery.rs:1390`](../../../../apps/worker/src/delivery.rs#L1390)).
Worker authorization, session binding, input admission, native transport,
and Receipt are internal stages. Codex can spawn one `queue --help`
probe and one `queue --thread` submission in the native path
([`delivery.rs:1549`](../../../../apps/worker/src/delivery.rs#L1549),
[`delivery.rs:1622`](../../../../apps/worker/src/delivery.rs#L1622)).
The Claude socket fixture has no native child executable. It validates native
write and scopes the reader. The actual app noticing or consuming the input
and the person or agent understanding the body are separate boundaries.

In the deliberately restarted/retried Message cohort, sender invocation
start to simulated native socket frame was 1,093 / 2,100 / 2,100 ms
(p50/p95/p99, six), and to successful recipient CLI exit was
1,163 / 2,165 / 2,165 ms. The latter includes the intervening denied read.
These are descriptive recovery-fixture spans. Steady-state send-to-window,
visible turn start or attention, and elapsed time for an agent to finish
reading were not measured. A Receipt or queue acknowledgement does not
establish any of those outcomes.

#### Capacity, PATH and sender-visible state

| Interval or condition | What the current version does | What the sender can see |
| --- | --- | --- |
| Task accepted → Worker starts handling | The Server commits Task and offer before dispatch. A Worker connection handles one active offer, holds one next work offer and has one separate optional Message slot. Three work offers can fill active + next and defer the third with `worker_at_capacity` before input. This is a bound on Worker input processing, independent of how many model turns are running. It keeps one next work item ready and limits speculative custody and admissions. No measured optimal depth is established. | `task create` confirms recording and reports its current delivery outcome. Later scoped `team show` and Task list expose pending/deferred/recovery details. The initial CLI response is not a subscriber to later transitions. |
| Capacity deferral → retry | A new recoverable deferral first becomes due after 1 s from discovery, then readiness checks back off by 2, 4, 8, 16, 32 and 60 s. An existing recorded recovery outcome discovered after restart starts at 60 s. These are due times, not a delivery SLA: cadence, another check, local route eligibility, admission and read load may delay them. A positive check leads to a fenced successor only with proven non-submission. | `team show` separates pending state, deferred reason and recovery status. Historical deferral and the current attempt are distinct. |
| Message accepted → notice handed off | The private body is already readable. A one-second discovery cadence offers the body-free notice when eligible. One pending notice slot has lower priority than queued work. Durable pending caps are 256 across the Server and 8 per recipient, with a five-minute deadline. Verified pre-input retry uses 1, 2, 4, 8, 16, then up to 30 s backoff. An overflowed optional notice can remain pending for a later generation; unknown input is not a reason to repeat. | A same-Command-ID Message write lookup reports recorded state and the current notice disposition. The sender obtains evidence about notice handling, not a recipient read confirmation. |
| Worker selects Codex or Claude → agent accepts input | On a direct Codex route one explicit PATH scan searches for the executable, then both children use that absolute path. A launcher resolving its interpreter through PATH may search again in both children. Herdr and the Claude native socket route use sockets and do not search for a Herdr executable on the offer path. At the reported ~11 ms per visited missing entry this suggests ~11 ms per affected direct Codex attempt, up to ~33 ms for one reached entry in the known interpreter-launcher searches. A recovery readiness probe may repeat the first portion. | The sender cannot see the path probes or the native consumer queue. Enrollment-time filtering would help fresh registrations and could remove temporarily unavailable directories. Retained plans do not update merely because the calling shell's PATH changes. See [PATH lookup diagnosis](../../worker/managed-worker-path-lookup.md). |
| Native acceptance → visible turn and receipt | Codex can queue input until the thread is ready. A turn-start hook and persisted receipt occur separately from submission and pane display. The author reported normal observations of 4–10 s and one ~54 s report without deferral/retry evidence. The recipient was possibly in a different turn; stage attribution and frequency are unverified. | An available activity observation in `team show` is a point-in-time snapshot. It can suggest that the pane is busy, but cannot attribute a particular delay to that pane or reveal queue position, remaining turn time, or a scheduled start. A pending delivery or missing Receipt does not diagnose why. |

Source: [Worker queue and overflow](../../../../apps/worker/src/connection.rs#L1119),
[pre-input capacity report](../../../../apps/worker/src/delivery.rs#L63),
[Task recovery scheduler](../../../../apps/server/src/workers/registry/recovery.rs#L237),
[Message notice admission](../../../../packages/storage/src/ledger/message_notices.rs#L108)
and [retry](../../../../packages/storage/src/ledger/message_notices.rs#L501),
[sender Team status](../../../../apps/cli/src/formation.rs#L991),
and [observed activity fields](../../../../apps/cli/src/run_member_status.rs#L55).
The existing bounded server fixture
[`deferred_capacity_burst_recovers_once_on_the_same_connection`](../../../../apps/server/src/workers/tests.rs#L3792)
passed on disposable SQLite in this checkout. This is a correctness check,
with no trial of native turn duration. Historical [cross-machine delivery
timings](../../formation/cross-machine-delivery-latency.md#results) are useful
for Receipt stage ranges and have a separately documented gap between
queue insertion and the visible turn. No new authenticated native turn or
off-host latency sample was run.


### One successful invocation

Counts are exact for the amended fixture unless labeled as inferred. There is
one Azami process and no child executable in each of these CLI paths. A
successful local observation is one subscription and one snapshot on separate
Unix socket connections, with no retries observed in the fixture. Counts of
these connections and the TCP pool counts are inferred from the call sites
and successful traced calls. SQL is awaited statements plus successful
transaction boundaries. `SELECT` includes the advisory lock and other
read-side bookkeeping, so the class is lexical. Savepoint statements are in
the Other column. Rows include repeated rows from distinct statements and
driver-reported rows returned; they are a fixture cardinality only.

| Command | Local observations / socket RPCs | HTTP RPCs | Cold transport pools inferred | PostgreSQL entry + body | SQL reads / writes / other | Tx / rows returned |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Task list | 2 / 4 | 2 | 1 | 6 + 9 = 15 | 9 / 0 / 0 | 3 / 27 |
| Task read | 2 / 4 | 2 | 1 | 6 + 14 = 20 | 12 / 0 / 0 | 4 / 36 |
| Task wait, ready first page | 3 / 6 | 3 | 1 | 6 + 9 = 15 | 9 / 0 / 0 | 3 / 27 |
| Message read, exact | 5 / 10 | 6 | 3 | 26 + 7 = 33 | 21 / 0 / 0 | 6 / 57 |
| Message write, by name | 5 / 10 | 7 | 4 | 26 + 37 = 63 | 37 / 10 / 2 | 7 / 55 |
| Team show, seated | 2 / 4 | 2 | 1 | 6 + 9 = 15 | 9 / 0 / 0 | 3 / 27 |

The structural counts were identical in all six measured arms and agree with
the prior [shared-entry counts](../../storage/shared-command-entry-counts.md),
[Message SQL counts](../../storage/team-message-sql-counts.md), and
[batched wait counts](../../storage/task-wait-batch-counts.md). The latter
explains why eight empty targets still use 15 exchanges for the first batch.
The scoped guard also observed 19 for a wait requiring a continuation page
and 3 for an Operator Team show. Neither is an authority-equivalent comparison
with the ready seated path.

The prepared Task/Team route uses `PrepareFormationEntry` and
`ExecuteFormationEntry` on the same transport. Wait opens the reader and
then issues the first batch as a separate execute, with one additional local
check. See [CLI Prepare](../../../../apps/azami/src/formation_entry.rs#L13),
[wait reader](../../../../apps/azami/src/formation_entry.rs#L762),
[client reader](../../../../packages/client/src/formation_entry.rs#L237), and
[Herdr subscribe and snapshot](../../../../plugins/herdr/src/observation.rs#L46).
Message performs two negotiations, seat discovery, and Prepare/Exchange of
the Member credential before one read or two write requests. These are its
five entry RPCs and six or seven total. The body RPCs additionally verify
Worker authority, current placement and observation in storage. See
[CLI setup](../../../../apps/azami/src/team_messages.rs#L52),
[member channel](../../../../packages/client/src/lib.rs#L1538),
[Message client](../../../../packages/client/src/team_messages.rs#L61), and
[Message storage authority](../../../../packages/storage/src/ledger/messages.rs#L351).

### Timing at measured boundaries

All values are milliseconds, nearest-rank p50 of six measured invocations.
The last column is the largest absolute whole-invocation difference among
three A/A pairs. Each column uses its own sample median. These intervals
nest and do not add. Spawn to main uses the same machine's wall clock across
parent/child. It includes scheduling and loader startup. Main to runtime
includes argument parsing. The remainder includes configuration and
credential-file work, framing/decoding outside the measured spans, and
teardown; those costs were not separately measured.

| Command | Spawn to exit | Spawn to main | Main to runtime | Local checks | HTTP response headers | Server entry | All server RPCs | Logged SQL elapsed | Presentation | A/A max wall delta |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Task list | 23.39 | 7.21 | 6.53 | 0.73 | 5.79 | 2.04 | 4.54 | 2.01 | 0.15 | 4.36 |
| Task read | 23.69 | 7.18 | 6.79 | 0.67 | 7.49 | 2.09 | 6.02 | 2.93 | 0.06 | 8.16 |
| Task wait | 25.42 | 6.78 | 6.74 | 1.02 | 6.17 | 2.12 | 4.45 | 1.86 | 0.05 | 6.25 |
| Message read | 28.00 | 6.52 | 4.17 | 1.46 | 12.47 | 7.48 | 9.30 | 4.06 | 0.02 | 8.84 |
| Message write | 38.41 | 7.24 | 4.72 | 1.43 | 21.93 | 6.71 | 18.83 | 10.78 | 0.03 | 6.58 |
| Team show | 24.61 | 7.12 | 6.78 | 0.66 | 5.20 | 1.67 | 3.95 | 1.70 | 1.52 | 4.37 |

**Server entry** is elapsed handling of preparation and credential/seat RPCs;
it includes their SQL. Authority checks inside the body RPCs are also in
the total; their CPU-only cost was not measured. SQLx elapsed includes the
driver-side wait it reports, excludes the implicit BEGIN and does not
isolate database execution or lock occupancy. The fixture spends no time in
TLS. The separate control's TCP connect p50/p95/p99 was 0.46/1.20/1.20 ms for
HTTP and 0.54/1.78/1.78 ms for HTTPS; incremental HTTPS connect-to-TLS-ready
was 2.53/5.93/5.93 ms. Ten measured pairs plus one warm-up, all returned the
same body and 200. These values are descriptive for this host and cannot
supply the timings of the individual Azami connection phases on remote
deployments. The first series had a maximum whole-command paired delta of
53.40 ms; the amended series was quieter even though no quiet window was
reserved. Sub-millisecond savings are not detectable as end-to-end effects
with this sample.

### Originals and cleanup

- First A/A series (large sample journal, summarized in Results), SHA-256
  `28764ad3880b2f18a42db21f55320ea7713ada2d4cd64a52128c090d125873c5`.
- Amended A/A series (large sample journal, summarized in Results), SHA-256
  `4577a5e093681bde93dacb8606c832c3897aaac951a7a57f6a960359dfcc6d69`.
- [TCP/TLS control](../hot-path-fixture/connect.csv), SHA-256
  `f47e0d0ed66907989269815ad277175db307dfefbc53d08b8781997942a5fde7`.

The first two lines after the platform and PostgreSQL version in each journal
give SHA-256 for the instrumented CLI and fixture test binary, in that order.
The journals retain all warm-ups and sampled observations; no workload
attempt failed or was excluded. Neither series changed the checked-in binary
or used a deployment ledger. Each disposable PostgreSQL server shut down
successfully. The TLS probe closed both listeners and removed the temporary
certificate directory. Temporary build and DB artifacts stayed on local
temporary storage for verification; only the allowlisted numeric journals
and synthetic fixture procedure are committed.

### Checksums for accompanying artifacts

- [instrument.ts](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/instrument.ts) — SHA-256 `7cd73e34a4589aaef86e8f4d43b9bde643d4bffc43f4313ea8eea7a36c0d7607`.
- [run.sh](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/run.sh) — SHA-256 `ec3b510e0311b8793ca61213ecc9f7475a4868f9fc30758620c0af80a212cb33`.
- [summarize.ts](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/summarize.ts) — SHA-256 `1d6cdaeb03b58f73d5ab3c0032602a4e8bf8899022eb4dab7ba33d2da0831b9c`.
- [connect.ts](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/connect.ts) — SHA-256 `3876369520f0a925ca9eab344740f3a8d3ca6baa777ac92ffc9c0e4b8c0bfe55`.
- [watch.ts](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/watch.ts) — SHA-256 `822cf83787a7df29cfc728837a5cdf4fa27b1bb5edfca1259f1331335667282e`.
- [watch-run.sh](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/watch-run.sh) — SHA-256 `26695230fa94e84a8d3007f53157d0f42eb2d0870faa5a725eb0672ff8037c9f`.
- [watch-summary.ts](https://github.com/Miraius-LLC/azami/blob/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/hot-path-fixture/watch-summary.ts) — SHA-256 `1c4b53dd9185ed87a9b9b27fd33e8f669e74c5bb5674a10c8ad40ad13fd5e7eb`.

## Decision

Keep this as a baseline. The initial hypotheses below are retained for comparison with the updated watch priorities. Counts are repeatable within the registered fixture;
wall time depends on machine load, database placement, output format and
recipient state. In descending order of expected benefit within each affected
path, the following are hypotheses, with approximate touched Rust lines
before tests. No candidate was implemented or timed.

| Rank | Candidate and affected path | Work removed and time hypothesis | Size and risk |
| --- | --- | --- | --- |
| 1 | Wake the recipient's existing Message scan after a newly pending notice commits. | Removes up to one normal periodic scan interval from the eligible idle route at an ideal one-second scan cadence, about 0.5 s with uniform independent arrival and a one-second cadence. Adds one coalesced in-memory wake; no saved foreground CLI or SQL exchanges, and a wake can cause an earlier scan. Recovery timings above cannot verify the normal-path gain. | Roughly 30–60 lines across storage result and Server scheduler. A post-commit hint may be lost and must keep the periodic fallback. Keep the notice private, retain reservation and generation checks, and avoid wakes for lookup, unrelated Nodes or replay. |
| 2 | Reuse the same per-invocation transport for the same origin across Message discovery, credential exchange, and body requests. | Three pools to one for read, four to one for write on a healthy persistent connection; two or three fewer cold connection attempts. Same 6/7 RPCs and 33/63 SQL exchanges. The local control gives a rough ~6/~9 ms TLS planning estimate from two/three saved TCP+TLS handshakes at its median. Actual remote savings depend on RTT and reuse; HTTP loopback alone is unlikely to distinguish them from A/A noise. | Roughly 20–50 lines if ownership can remain in the invocation. Keep independent Worker and Member headers, same-origin verification, negotiation, deadlines and non-replay classification. Avoid a global pool or any credential cache. |
| 3 | Evaluate fetching a Task report page and its authorized bodies in the same storage snapshot. | On a nonempty report page, potentially 20 → 16 exchanges by removing one BEGIN/COMMIT, one Worker-registration read and one history read. Keep the body lookup and current observation check. No RPC savings. Approximately ~1 ms at local statement scale; off-host the estimate includes four avoided database exchanges and the eliminated replay of one history. | Roughly 35–70 lines and moderate authority risk. Separate body lookup currently rechecks permission in a later snapshot. Agree on the concurrent revocation/placement contract first, verify retained-body expiry and page positions, and preserve the pre-output live check. |

No case for fresh work on runtime startup or root-store replacement from
these data. The prior [startup exploration](../startup/cli-runtime-startup.md)
and [standalone client decision](../../decisions/cli-runtime-startup.md#trial-standalone-client)
did not establish a first-output improvement. [Direct stubs](../../client/connect-latency.md)
were within A/A variation. [Wait batching](../../storage/task-wait-batch-counts.md)
already removed the multi-target RPC multiplier. The poll is idle work by
design; reducing its interval globally would increase work for every waiting
agent. Replacing Message's scoped read/write entry, adding a daemon, moving
body text into the notice, or changing database backend has no justified
benefit here. The last two would also change privacy or deployment semantics.

### Priority after the watch measurements

Review the reproduced active-wait replacement refusal as a correctness
finding before using that path's timing to choose an optimization. The three
hypotheses below supersede the earlier ordering. All times and changed-line
ranges are estimates; no candidate was implemented.

| Rank | Candidate | Time and work delta | Change cost and risk |
| --- | --- | --- | --- |
| 1 | Compare a two-second idle sweep cap and a commit-triggered held read. | Shaves up to 3 s off the nominal idle sleep, or 1.5 s at the median of uniform arrivals. Steady single-batch wait grows from 12 to 30 RPC/min and 48 to 120 SQL exchanges/min per waiter, plus 18 extra local observations/min. Initial 250 ms behavior is unchanged. | Roughly 5–15 Rust lines plus fixture changes. The added load can slow everybody, especially with many histories or waiting coordinators. See the held-read comparison below. Measure at real concurrent waiter counts before changing the default. |
| 2 | Evaluate returning the **matched** report body through the existing wait command. | If the same authorized snapshot needs one extra body query, the current fresh `task read` (one process, two HTTP RPCs, 20 SQL exchanges) is replaced by one SQL exchange. The fixture's extra CLI was 28–30 ms p50; user/agent invocation time is outside that number. | Roughly 40–100 Rust lines plus wire/output contract and tests. Current wait explicitly promises metadata; decide that contract first. Preserve exact Progress and Result matching, body expiry and response size, and never attach unmatched bodies. |
| 3 | Signal the recipient's existing Message scan after a new notice commits. | Can remove most of the ideal one-second scan phase for an idle eligible recipient. No change in foreground SQL or RPC counts. A signal may advance a background read; coalesce it and count background scanning. This will not shorten a turn already in progress. | Roughly 30–60 Rust lines. Keep the durable notice, periodic fallback, binding checks and suppression of unknown-input repeats. Measure steady-state separately from the recovery fixture. |

Defer Message transport pooling for this priority order; its counts and TLS
estimate remain in the previous table. Keep the current Worker queue depth
until repeatable capacity/backoff measurements show it causes avoidable
latency without evidence of an active agent wait. Do not use the 54-second
case to justify increasing capacity, re-submitting input or trimming PATH
globally. A new push protocol, durable watcher or unconditional interval
reduction would add more authority/renewal state or continuous load.
Reconsider a commit-triggered authorized wait only if the two-second
comparison misses the latency goal or exceeds its load budget.


#### Shorter polling versus a held read

Both compare one seated waiter, a stable reader, one batch per sweep,
no incoming reports for the load count, and the same database. Numbers
exclude initial preparation/open (2 RPCs and 11 SQL exchanges) and
network or query duration. A matching Result or fresh Progress still
uses the existing authorized read. The phase estimates assume uniform
arrival between scheduled checks. They are not measured tail latencies.

| Option | Delay to a Report with a healthy connection | Idle foreground RPC/min | Idle PostgreSQL exchanges/min | Approximate Rust change |
| --- | --- | ---: | ---: | --- |
| Current 5 s CLI cap | Up to 5 s of idle sleep, about 2.5 s median phase. The fixed near-worst-case fixture measured 4.98 s after writer exit. | 12 | 48 | Baseline |
| 2 s CLI cap | Up to 2 s of idle sleep, about 1 s median phase. First 250 ms remains. | 30 (+18) | 120 (+72) | About 5–15 lines, plus fixtures. No held Server request. |
| Hold existing read for at most 15 s; signal after Report commit; recheck at least every 5 s | For a matched commit signal, scheduler wake + one authorized SQL batch + reply transmission; no intentional periodic sleep on that path. A missed signal uses the existing nominal 5 s discovery bound. The reply does not await another client poll. | About 4 (−8) | About 48; up to 64 if an expiry recheck and next admission both read. Also add 4 for each extra wake that requires a recheck. | Roughly 100–200 lines across CLI/client/server, plus tests and amended contract. More in-flight time and a commit/wait race to verify. |

With one initial query then no fallback query until the next 15 s request,
the held read would cost 16 idle SQL exchanges/min. It could also leave
an unseen Report for up to 15 s if the signal is lost. Do not use that
figure for the five-second fallback design. For the latter, a wake only
prompts a fresh authorized batch read. Register the interest before the
initial read or use an ordering check, so a commit between that read and
sleep cannot disappear. Release each read transaction before sleeping.
Keep the original scoped reader, work order, wait deadline, cancellation
and the existing server drain budget. A pending wait must release its
request on drain and use the same authority when the replacement becomes
ready. No permanent watch record or body in the signal. Each check can
still replay the Team history, so count SQL **and** rows per check, and
count unrelated wake-ups and simultaneous open requests under load.

The short-cap trial has the smallest change and establishes how much
increase in idle reads the shared Server can tolerate. The held-read
trial becomes the stronger alternative if latency must improve without
raising idle SQL. Preregister paired measurements against both the
5 s baseline and the 2 s alternative. Compare writer-to-wait p50/p95,
RPCs and SQL per idle waiter-minute, unrelated write/read latency, and
open requests. Deliberately cover report arrival during registration,
lost signal, timeout, interruption and replacement. Both options leave
the extra CLI needed for body access as a separate question.

## Revisit conditions

First repeat the pending-wait replacement with graceful direct TLS and an
independently seated reporter and waiter. Keep one Result and the original
wait invocation, record renewal versus new-command time, and compare with the
same arrival phase on one Server. For poll-cap comparison, hold active wait
count and history size fixed and require the improvement to exceed A/A
without unacceptable extra SQL or an unaffected-command regression.

Compare a Message notice wake if a matched no-restart idle-Worker fixture
shows a meaningful wait between commit and first offer. Compare
separate monotonic commit/offer/native timestamps against A/A spread with a
preregistered arrival phase, then require one input, identical Message ID
and working reconnect/poll fallback. Measure actual pane attention separately
using the [native acceptance boundaries](../../decisions/defer-codex-delivery-stage-measurement.md).
For connection reuse, compare exact Message read and named write under
matched TLS and check TCP connections as well as unchanged auth RPCs, SQL
counts and CLI outputs. For single-snapshot report reads, use nonempty
and expired bodies plus concurrent seat/revocation scenarios and require
four fewer exchanges before doing any wall-time comparison.
