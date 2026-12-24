+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Survey Message and Member latency after the command cutover"
status = "On hold"
reason = "Successful command p95 stayed below 53 ms and idle Codex read-start p95 was 56.12 ms. Four prepared Message queries switched plans without a sustained slowdown."
revisit_when = "Repeat the seated reads, restored PostgreSQL writes and owned delivery under the same or a recorded busier workload if any successful p95 reaches 100 ms."
+++

# Survey Message and Member latency after the command cutover

> Historical fixture source at `0f062f052`: [`docs/experiments/cli/message/survey`](https://github.com/Miraius-LLC/azami/tree/0f062f0524bd81dbc489fcfb40e8abe67b6b16d0/docs/experiments/cli/message/survey).

## Preregistration

- Question: Which Message or Member commands exceed the current latency
  thresholds? Classify p50 or p95 of at least 500 ms as fix required and
  p95 of at least 100 ms as a candidate. Distinguish CLI startup, transport,
  Server work and SQL where the observations support that attribution.
- Revision: Installed release CLI at `8c113febfe2abf9a5fa2c9a7b9ade424992444ea`.
  There is no candidate implementation. Use the same revision for any
  isolated Server, CLI and Worker. Start with warm steady-state measurements.
- Fixtures: Use the existing authenticated seat for read-only Message and
  Member invocations. Use a private, stopped Ledger backup restored to a
  disposable PostgreSQL 19 instance with ANALYZE for writes and synthetic
  delivery. The public record contains no backup content, credential or
  live locator. No write benchmark may use the deployed Server.
- Sampling: Two warmups excluded, then 20 attempts per route. Run two
  cohorts on the same version for A/A variation. Record monotonic wall
  time, status and attempt number. Keep every attempted sample and compute
  percentiles only for exit 0. Use the median and nearest-rank p95. On a
  reused database session compare the first five executions with executions
  six through at least ten and record the plan counts. Do not infer an
  application pool's plan choice from a single psql session.
- Read matrix: `member show`, `member show coordinator`, `member list`,
  `member show MEMBER` for the caller's own ID, `member list TEAM`,
  `message read`, full and short Message IDs, `message read --history`,
  history continuation,
  `message list`, `message list --undelivered` and the read-only
  `message write -c COMMAND_ID` lookup. Use JSON consistently.
  `--version` measures the process and version-output floor. If a
  successful latest read or sent row is unavailable, keep the failure and
  mark its dependent selector unmeasured.
- Write matrix: Add to a vacant Role, add a new Role, move to a Role,
  recover a Member to a different observed window, delete a Member, send
  to a same-Team Role, and send to another Team. Use distinct synthetic
  Messages and restore identical database inputs for the two cohorts. A
  supplementary ready-window cohort uses the actual owned Codex runtime
  with a loopback model and measures receipt of the exact new body as
  input to that model, with one durable receipt and one input per Message.
- Measure in runs near one minute under the shared queue and an exclusive
  timing lock in the reserved ten-minute window. No timed block may exceed
  two minutes. Record load before and after each block. Keep outside-window
  pilots for reference. Exclude the known RUNS
  replay query and Node Team list, and do not reconsider the previously
  declined delivery preparation and cancellation-index changes.

## Conditions

The stopped backup restored and ANALYZE completed on PostgreSQL 19.0.
It contains 3,753 Ledger Events before fixture setup. Each cohort starts
from a private clone of this analyzed database and uses synthetic Teams,
seats and Message bodies for changes. The native delivery probe uses an
isolated home, local model, Worker and Server. The read probe discards
response bodies and keeps only status, timing and output row counts.

- Client host: arm64 macOS 27.3, 18 logical CPUs, 64 GiB of RAM. Live
  reads travel to the deployed TLS endpoint. Transport controls use
  anonymous requests to the same endpoint and count fresh connections.
- The exact deployed CLI also drives both local fixtures. Its SHA-256
  is `2cbc17c0bbe9eaf16971215d2724b7ce76424a459f153663e85ac1c31ea2429d`.
  The synthetic delivery cohort runs Codex 0.180.0, SHA-256
  `80203a1d83c9e8ec14ae4089f33adc3cd0d9df1007498cb129f14b2fe811316c`.
  The SQL-counting Server is an in-process debug build of the same product
  sources. Its checkout differs from the measured revision only in a
  development guide and the xtask binary.
- Backup SHA-256
  `5c92d72147e3647c4c61128cacf41e415b8787f2c92a32461d6f974a0a51ec7a`.
  The backup and private fixture logs are held by the project maintainers.
  Keep the backup and every body and identifier out of public evidence.

### Measured boundaries

- CLI wall time includes process start, local identity resolution, any
  network and service work, and output. The version command bounds only
  a small CLI startup path. The anonymous TLS control gives context for
  the remote network path and does not time the authorized RPC.
- The in-process trace sums request-span wall time and SQLx execution
  spans within the request. SQLx timing includes the database exchange,
  and there can be overlap with asynchronously scheduled work. Report
  the sums independently. The count estimates exchanges from logged
  statements and both transaction boundaries. The SQL plan probe uses
  the actual generated storage statements and reports PostgreSQL
  execution and planning times separately on one connection per case.
- Delivery request injection to model input includes the sender's PTY
  and toy-model tool dispatch. Acceptance to model input removes that
  leading path using the timestamp carried in the successful send.
  Durable receipt recording on the owned route can set both outcome
  and start together. Their equality cannot time the worker handoff.

## Results

The preliminary readiness pilots are outside the timing window.

| Pilot | Outcome |
| --- | --- |
| Write fixture, first invocation | Build command used the wrong package selector and exited 101 before running a test. The corrected invocation built the fixture. |
| Write fixture, first isolated run | Same-Team Message and add succeeded. Move and delete failed with exit 2. The fixture passed an exact-ID selector syntax those commands do not accept. |
| Write fixture, next isolated runs | The initial window move attempt failed with exit 5. The successful fixture observes the old pane's disappearance and passes the target pane ID for the recovery. There was no application change. |
| Native delivery fixture, first isolated run | The unrelated first-Task check saw a recovery ID under the restored Ledger. The delivery probe moved to the directly relevant point after verifying both seats. |
| Native delivery fixture, readiness trial | The local model received both warmup Messages and the one trial Message. The fixture confirmed one input and one durable direct receipt for each. |

### Quiet-window A/A

All six timed blocks completed within 08:20:15–08:22:51 UTC. One-minute
host load was 1.43–2.12 at the timed boundaries. The shared queue and the
exclusive lock serialized the local blocks. Per-case results use 20
attempts after two warmups in each of two same-version cohorts. There
was no A/B candidate. The ranges below report pooled values across
successful cases in a group. The full table retains both A/A cohorts.

| Operation | Pooled p50 (ms) | Pooled p95 (ms) | Attempts and exits |
| --- | ---: | ---: | --- |
| CLI version | 3.25 | 3.42 | 40/40 exit 0 |
| Member show, self | 22.08 | 52.77 | 40/40 exit 0 |
| Member show, explicit own ID | 22.08 | 24.97 | 40/40 exit 0 |
| Member list, implicit or specified Team | 20.06–21.67 | 23.57–24.13 | 40/40 per case exit 0 |
| Member show, coordinator from an ordinary Member seat | N/A | N/A | 40/40 exit 15 |
| Message read, latest, full/short ID or continuation | 19.70–20.32 | 21.51–25.72 | 40/40 per case exit 0 |
| Message read, history | 20.85 | 45.64 | 40/40 exit 0 |
| Message list, recent | 20.63 | 47.65 | 40/40 exit 0 |
| Message list, undelivered | 21.30 | 25.29 | 40/40 exit 0 |
| Message write, lookup of a recorded command | 20.44 | 50.51 | 40/40 exit 0 |
| Message write, same-Team Role / another Team | 22.66 / 23.55 | 25.10 / 26.94 | 40/40 per case exit 0 |
| Member add, vacant / new Role | 18.92 / 19.79 | 20.68 / 24.72 | 40/40 per case exit 0 |
| Member move, Role / window | 14.72 / 27.76 | 18.24 / 30.03 | 40/40 per case exit 0 |
| Member delete | 15.03 | 15.69 | 40/40 exit 0 |
| Sender trigger to exact body in idle Codex model input | 49.34 | 56.12 | 40/40 exit 0 with one input and one durable receipt |
| Message acceptance to exact body in idle Codex model input | 23.00 | 29.00 | Same 40 deliveries |

The largest live read was 87.56 ms in history. The highest pooled read
p95, self Member show, was 56.19 ms in A and 22.92 ms in B. P95 for the
Message history, recent sent list and write-outcome lookup also moved by
22.44–28.82 ms across A/A. The pooled medians place these routes near
20–22 ms. The isolated write and delivery tails were more stable. A/B
with differences inside these ranges would be inconclusive.

### Attribution

- Connection: anonymous HTTPS was 9.15/9.65 ms p50/p95 with a fresh
  connection on each of 20 samples. TLS took 6.81/7.30 ms. On the
  existing connection, total was 0.45/0.56 ms across 20 requests and no
  new connection. The control gives the size of connecting in this
  window. It cannot identify the slower outliers of authenticated reads.
- Server and SQL: a local Message send used two RPCs and 45 exchanges
  to a same-Team Role or 47 to another Team at the median.
  The summed server-span medians were 15.69/16.37 ms, of which SQLx
  spans were 12.59/13.28 ms. The server accepts and then offers the
  delivery in [team_messages.rs](../../../../apps/server/src/workers/team_messages.rs#L280).
  Local read controls used two RPCs, 11–16 exchanges, 5.86–7.41 ms
  in RPC spans and 3.79–4.78 ms in SQLx spans at the median. The observed
  local and deployed paths have different network and data conditions.
  Subtracting one percentile from the other cannot time a deployed RPC.
- Window move: the high-water mark among writes was 30.03 ms p95.
  Its median four RPCs and 42 exchanges include an initial verified Member
  view and Prepare/Execute in
  [formation_entry.rs](../../../../apps/azami/src/formation_entry.rs#L2430).
  It spent 19.70 ms median in request spans and 12.88 ms median in SQLx
  spans. The same-team simpler Role move uses two RPCs.
- Reused PostgreSQL connection: on
  [the inbox](../../../../packages/storage/src/ledger/messages.rs#L1706)
  and both [sent-list forms](../../../../packages/storage/src/ledger/messages/sent.rs#L299),
  all eight sessions switched on execution six. Each ended with five
  custom and 17 generic executions. Median execution time for each
  form in each cohort was at most 0.206 ms before and 0.171 ms after the
  switch. The maximum was 0.368 ms. The first generic call can plan again,
  but no sustained slowdown appeared on this restored input.
- Delivery: the trigger-to-accept portion was 26.62/28.55 ms p50/p95.
  The PG VM clock was 11–13 ms behind the client on both sides of both
  cohorts. Acceptance-to-model values include the midpoint correction and
  have approximately ±1 ms of clock uncertainty plus timestamp rounding.
  The stored start was 21/27 ms p50/p95 after acceptance and was within
  29 ms on all 40 sends.
  Both stored delivery timestamps coincided in this fixture, so they
  cannot separate the Server offer from the Worker's handoff. The
  model input gives an independent read-start boundary. This cohort
  covers a ready idle owner and a local model. Busy turns, remote model
  response time and Claude were outside this cohort.
- The coordinator selector failed with
  `client_member_credential_rejected` from the ordinary Member seat.
  [select_overview](../../../../apps/cli/src/member_current.rs#L208)
  filters only authorized rows, then rejects when there is no unique
  row. The failed requests stay in the denominator and contribute no
  latency to successful operations. The measured Member move routes
  were Role reassignment and window recovery, separate from the optional
  fresh Claude launch.

### Originals and teardown

- [Per-case pairs and exit counts](survey/evidence/summary.tsv),
  [sanitized samples](survey/evidence/samples.tsv),
  [conditions](survey/evidence/conditions.tsv),
  [request and SQL counts](survey/evidence/phases.tsv), and
  [transport samples](survey/evidence/transport.tsv).
- [Clock bounds](survey/evidence/clock-bounds.tsv),
  [durable stage A](survey/evidence/durable-stages-a.tsv),
  [durable stage B](survey/evidence/durable-stages-b.tsv),
  [prepared plans A](survey/evidence/plans-a.tsv), and
  [prepared plans B](survey/evidence/plans-b.tsv).
- [SHA-256 of the tracked evidence](survey/evidence/checksums.txt).
  The fixture process logs and full backup are restricted originals.
  The public scripts in [survey](survey/) reuse the checked-in CLI and
  native Codex fixtures on a disposable database. Apply the overlays in
  a disposable checkout, build the two test binaries, start each fixture
  with the runner and open the control socket only after the warmup marker.
- All four fixture processes exited with code 0. The disposable PG
  container and its port were released, and the control socket paths
  were removed. The original backup and restricted logs remain available.

## Decision

There was no measured successful path at the 500 ms fix threshold or
the 100 ms candidate threshold. Keep this as a baseline and make no
product change from it. Clock-calibrated read start on an idle owned
Codex window also stayed below both thresholds.

## Revisit conditions

If a deployed read crosses 100 ms p95, keep the exact successful scope
and instrument that request's entry and body phases before changing a SQL
query. If window recovery crosses the threshold, first test folding the
existing Member-view lookup into Prepare while keeping verified scope.
For a delivery regression, measure Worker offer pickup and model input
with the same message and window state. Require A/A followed by paired
A/B before claiming improvement.
