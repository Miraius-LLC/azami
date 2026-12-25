# Tasks

## 1. Integrate with the existing read path

- [ ] 1.1 Integrate 8e11ef66 or its landed read-credential retry classification and unify
  the held/short read recovery path. Preserve the same placement, consumed
  positions, remaining deadline and typed refusals. Carry forward the
  existing idle-then-replace exit-6 regression before timing the candidate.
- [ ] 1.2 Add the short/held behavior to the existing batch RPC and regenerate
  protocol bindings. Reuse the common successful Report submit boundary,
  one broadcast channel per Team and the Server-phase receiver. Verify both submission entry
  points, commit before subscription, commit between snapshot and sleep,
  burst coalescing, deliberately omitted signal, and rollback. Check that
  an empty batch caused by exhausted capacity does not spin or block
  unrelated commands. Assert transaction and pool reuse while sleepers
  are open, and receiver/permit release after disconnect.
- [ ] 1.3 Verify 1, 8, 9, 12 and above-16 targets, fair continuation draining, default Result
  followed by Progress, `--progress` plus `--after`, deduplication, expired or
  revoked reader, reseating, cancellation/closure with and without an
  existing Report, Ctrl-C, and insufficient remaining time for a hold.
  Test quiescing with no Report pending and during a read. Assert release
  inside the existing drain budget and resumption after replacement.
- [ ] 1.4 Fetch one body using the prepared reader and the existing Report
  authorization. Verify exact match across later Progress, paginated
  histories, resume and renewal. Test expiry, loss of authority between
  metadata and body, maximum body size, oversized rendered output,
  preserved cursors, exact fallback command, and terminal/JSON output
  parity. Align CLI help and the Task wait guide.
- [ ] 1.5 Confirm the preceding OpenSpec deltas are incorporated in order
  (`wait-for-task-reports`, then `batch-task-wait-reads`) before archiving
  this change. Validate both modified requirements against those sources,
  while keeping report delivery and report observation independent.

## 2. Compare latency and resource cost

- [x] 2.1 Extend the existing Formation hot-path experiment
  (`docs/experiments/cli/task/formation-hot-path-latency.md` in the research
  record, commit `b76a0eda`). Preregister pinned baseline/candidate and
  fixture hashes, one warm-up plus at least 10 alternating A/A pairs
  and 10 A/B pairs per timed cohort. Match database placement,
  transport, concurrency, arrival phase and data. Use disposable
  PostgreSQL and SQLite for correctness. Measure loopback PostgreSQL
  and separate endpoint direct TLS when an isolated fixture is available.
  Label unavailable cohorts and keep failures, originals, SHA-256, and
  the generated decision index with the candidate.
- [ ] 2.2 Measure write post-commit, writer exit, authorized match and wait
  exit with body. Report p50/p95/p99 for first-empty and capped-idle
  phases, Progress resume, 1/8/9/12 targets, including a last-target commit immediately before subscription, signal lost, and held request
  across replacement. Compare same commands and expected Report/actor
  including body. Use the separate `task read` exit as the baseline
  body boundary. For steady idle and bursts, compare 1 and 32 concurrent
  waiters across one and several Teams. Exercise cap and mixed foreground
  traffic. Record wait RPCs, SQL transactions/exchanges, rows replayed,
  Server CPU-ms per wall-second, open HTTP requests, pool occupancy and
  other command latency. Check CPU without verbose SQL tracing and count
  SQL in matched tracing arms. Use the shared heavy-check queue.
- [ ] 2.3 Proceed only if correctness and the existing drain budget hold,
  the capped-phase healthy-signal p95 improves beyond A/A spread and is
  at most 500 ms on loopback, and the idle resource check is at or below the baseline RPC and SQL counts in each cohort. Stop for a missed committed Report beyond fallback plus
  read/transport time, wrong/unauthorized body, cursor gap, excess
  shutdown delay, or reproducible CPU or unrelated command p95 regression
  above both 10% and A/A spread under the agreed shared load. Keep a
  stopped record. If long holds fail the cost gate, keep the short
  fallback and evaluate a shorter hold with the same authorized
  commit/read path before adding transport or per-Task infrastructure.

## Candidate decision

The [first held wait trial](../../../../docs/experiments/cli/task/held-task-wait.md)
stopped at the idle cost gate. The
[second trial](../../../../docs/experiments/cli/task/held-task-wait-qualification.md)
passed the registered loopback gates and the fixed-hold candidate
`f58d6f5d` was approved. With 1, 8, 9 and 12 Tasks, the 15-second idle
checks used three batch RPCs and 23 PostgreSQL exchanges. The
commit-to-body p95 was 5.9–7.7 ms across those four counts. The
pre-subscription test read the last Task's Report in all ten pairs.
The same-Team workload of 40 unrelated Progress writes met the CPU
gate. The 32-waiter test used one Team and verified concurrent writes,
shutdown within the existing drain budget, and resumption after restart.

Measurements across multiple Teams, saturation at the 64-request
limit, and direct TLS remain open. A lost notification during the last
hold can still cause the invocation to reach its original deadline.
The committed Report stays readable on the next wait.

## First trial verification evidence

- Nextest for the six touched crates passed 663 tests with 27 skipped.
  The first Cargo test run failed on the new closed-Team test's error
  classification and two Worker service tests. The closed-Team test now
  asserts the existing `run_actor_required` and exit 6 refusal. Both
  service tests also passed in the isolated Nextest run, and their focused
  tests passed on the base. The pending wait replacement and unadvanced
  Progress cursor tests passed.
- The disposable PostgreSQL Report CLI and fixed round-trip budget
  fixtures passed. Clippy, formatting, command surface with rendered
  English and Japanese help, tracked docs, and strict OpenSpec passed.
- The full workspace check, deployment TLS, the sustained latency tail
  comparison and the full capacity and pool-occupancy matrix were
  not run.

## Fixed-hold diagnostic verification

Candidate `f58d6f5d` passes the repeated 15-second idle count checks in
all four target counts. The fixed-hold diagnostic and remaining tail
and CPU qualification are recorded in the
[follow-up](../../../../docs/experiments/cli/task/held-task-wait.md#fixed-hold-follow-up).
The new paused-clock regression failed before the pacing fix. After it,
17 focused Nextest checks passed, including the pending wait replacement
and closed-Team body refusal. The disposable PostgreSQL count fixture,
including its short unary budget, and targeted Clippy passed.
