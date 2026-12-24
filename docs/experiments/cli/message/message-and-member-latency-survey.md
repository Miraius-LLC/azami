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
