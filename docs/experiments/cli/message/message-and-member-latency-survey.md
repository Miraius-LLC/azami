+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Survey Message and Member latency after the command cutover"
status = "In progress"
reason = "The survey will separate routine command time and the time until the destination starts reading."
revisit_when = "Repeat the same seated reads, restored-ledger writes and delivery stages on the pinned revision before testing a targeted change."
+++

# Survey Message and Member latency after the command cutover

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

Measured cohorts pending.

## Decision

Pending measurement. No product changes are proposed for this branch.

## Revisit conditions

Compare the same operation, scope and data shape at the stated thresholds.
Use a paired A/A followed by A/B before claiming a change improves latency.
