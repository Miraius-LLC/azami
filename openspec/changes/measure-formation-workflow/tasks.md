Remove `skip_specs` from `.openspec.yaml` when adding the spec delta.

## 1. Compare CLI and Worker rendering

Source: `add-localized-messages` task 4.2 and its latency design.
The [CLI presentation record](../../../docs/experiments/config/cli-presentation-startup.md)
supplies prior evidence. It does not measure the future live guidance path.

- [ ] 1.1 Measure CLI help from process launch through output completion
  in English and Japanese using the same baseline invocation for each
  language. Compare output and exit status, verify CLI contract parity,
  and document intended changes in help prose. Report elapsed p50, p95,
  and p99 separately for each language. Apply the 5 ms p95 regression
  budget to English and Japanese separately. If either language shows a
  reproducible p95 regression over 5 ms, investigate before adoption.
- [ ] 1.2 Measure Worker guidance from decoded Ledger facts through
  assembly of outbound bytes, before the adapter call. Compare rendering
  with a pre-rendered baseline using the same Delivery fixture, body
  bytes, and token. Verify byte equality. Record median user-space
  retired instructions per envelope with `perf stat -e instructions:u`.
  Subtract the paired baseline to report added work. Report elapsed
  p50, p95, and p99 alongside instruction counts. Investigate more than
  100,000 added retired instructions per envelope before adoption.
  If counters are unavailable, mark the Worker CPU result unmeasured.
- [ ] 1.3 Pin revisions, fixture digests, machine, toolchain, release
  profile, cache state, and load. Run one measurement at a time. Take
  30 A/A samples per side first, then alternate at least 30 A/B samples
  per side. Report sample counts and A/A spread. Effects within baseline
  variation remain inconclusive. Record findings under `docs/experiments/`
  and link the matching decision record. Web request timing belongs to
  the future localized Web implementation.

## 2. Measure native Delivery

Sources: `add-message-delivery` tasks 4.1–4.2 and its latency design.
The [Worker Message Delivery decision](../../../docs/experiments/decisions/worker-message-delivery.md)
records the evidence behind the route choices.

- [ ] 2.1 Measure Worker offer to adapter result on one monotonic Worker
  clock. From one server clock, measure dispatch acceptance to persisted
  `received` and to persisted `turn_started` separately when each stage
  can be established. Keep queue insertion distinct from hook-confirmed
  acceptance. Never subtract timestamps from different machines.
  Count timeouts and unconfirmed or missing Receipts separately from
  successful samples.
- [ ] 2.2 Use a fixed text fixture, one in-flight Delivery, the same
  server and Node, runtime configuration, and initialized session state.
  Pin the binaries, fixture digest, environment, warm-up, and sample
  counts. Establish an A/A baseline. Separate idle and busy sessions
  and compare only equivalent stages and conditions. Report elapsed
  p50, p95, p99, sample counts, variability, unsupported routes, and
  budget misses. For both native routes on a warm, idle local session,
  the provisional p95 targets are 250 ms from Worker offer to adapter
  result and 2 s from dispatch to evidenced `turn_started`.
- [ ] 2.3 Run controlled timing on a controlled host with real sessions
  and publish conditions, fixtures, methods, samples, percentile results,
  omissions, and limitations under `docs/experiments/messaging/`. Link
  the evidence from the decision record. Keep the timing advisory.
  Deterministic stage and submission-count tests stay in CI, and live
  route and recovery evidence stays in the Delivery acceptance checklist.

## 3. Measure Worker connections and projections

Source is `connect-workers-to-server` task 3.3 and its
[provisional Worker budgets](../connect-workers-to-server/design.md).

- [ ] 3.1 Evaluate the design's Worker connect, observation projection,
  repository read, Delivery overhead, and reconnect targets on a
  controlled single-host fixture with one paired Worker and a warm server.
  Use a warm local checkout and a 64 KiB blob for the repository-read
  target once authorized reads are available. For Delivery, apply the
  Worker overhead target with host I/O excluded, and report the
  server-local Receipt timing separately. Section 2 covers the native
  adapter result and evidenced turn start.
- [ ] 3.2 Pin the fixture, versions, and topology. Record warm-up, load,
  sample counts, p50, p95, p99, retries, failures, timeouts,
  missing Receipts, and repeatability under `docs/experiments/`.
  Distinguish cold and warm runs and separate native and terminal routes.
  Measure stage durations on one monotonic clock per process. Correlate
  cross-process stages by operation ID and use a controlled observer's
  clock for end-to-end elapsed time. Establish repeatability before
  applying a wall-clock CI threshold.

## 4. Measure Formation CLI operations

Source is `expose-formation-cli` task 3.4 and its
[CLI design](../expose-formation-cli/design.md). The
[CLI presentation record](../../../docs/experiments/config/cli-presentation-startup.md)
provides startup evidence for help output.

- [ ] 4.1 Use fixed Run fixtures to measure CLI startup and parsing,
  shared client round trips, and Ledger reads and writes separately.
  Distinguish synchronous CLI timings from asynchronous Delivery and
  interactive selection. Use section 2 for native Delivery timing.
- [ ] 4.2 Record fixtures, load, sample counts, p50, p95, p99, and
  failures under `docs/experiments/` with the reproducible command
  lines and measurement boundaries.
- [ ] 4.3 Measure interactive selection as a separate series with a fixed
  set of choices and a repeatable selection procedure. Time the interval
  from the choices first being shown to confirmation of the selection.
  Record the elapsed p50, p95, p99, sample counts, and failures separately
  from synchronous CLI operations and asynchronous Delivery under
  `docs/experiments/`. Count cancellations separately from completed
  selections.

## 5. Measure Run lifecycle

Source is Run lifecycle task 8.3 and its
[provisional lifecycle budgets](../establish-formation-run-lifecycle/design.md#verification-and-latency).
The [SQLite replay record](../../../docs/experiments/formation/run-lifecycle-replay.md)
records the functional replay checks.

- [ ] 5.1 Before the v0.0.3 release, time server commands on a controlled
  host from request acceptance to durable outcome. Record SQLite
  write-lock hold time,
  committed command-result replay, and replay duration through the saved
  sequence separately. Use public synthetic Runs with small and large
  histories, transfers with zero, one, and many open Assignments, atomic
  starts and seating plans of different sizes, and replays with later
  Events. Separate disjoint and competing Run workloads.
- [ ] 5.2 Follow the [experiment contract](../../../docs/experiments/README.md).
  For existing seating and replay paths, verify equivalent outcomes and
  measure A/A variation before alternating paired A/B runs. For new
  commands, pin the baseline inputs and compare later candidates against
  that baseline. Report p50, p95, p99, sample counts, and errors for each
  fixture, including slow and contended workloads. Evaluate the design
  budgets on a warmed single-host SQLite Ledger. Keep shared CI focused on
  functional invariants and fixture integrity.
- [ ] 5.3 Publish the record, safe fixtures, and publishable raw output in
  `docs/experiments/formation/`. Record each adoption decision in its
  own file under `docs/experiments/decisions/`.

## 6. Measure manual Integration

Source is `record-manual-integration` task 3.4 and its
[provisional Integration budget](../record-manual-integration/design.md#risks--trade-offs).

- [ ] 6.1 Once the Integration path is available, use a pinned small
  local repository on a controlled host. Measure Git verification and
  Ledger outcome recording separately and together. Evaluate the initial
  500 ms p95 target from ancestry verification through recorded closure.
  Track repository checks, CI, review, and Operator intervention waits
  separately.
- [ ] 6.2 Publish fixture, load, sample counts, p50, p95, p99, and
  failures in `docs/experiments/formation/`. Record each adoption
  decision under `docs/experiments/decisions/`. Keep deterministic Git
  fixture and replay checks with the owning change in CI.
