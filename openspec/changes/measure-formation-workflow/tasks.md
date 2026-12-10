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
