+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Resolve the adapter target through the Worker"
status = "Adopted"
reason = "The Worker lookup corrected target selection, with no measurable regression in the paired loopback Team show samples."
revisit_when = "Repeat on a managed Worker or a production-shaped route if local lookup delay becomes measurable."
+++

# Worker target resolution latency

## Preregistration

Measure elapsed process launch to successful JSON output for `azami --json
team show native-fixture` from the adapter-first reviewer window. The
baseline CLI resolves the adapter target itself. The candidate uses the
Worker's target lookup. Use the same enrolled Worker, loopback Server,
disposable SQLite Ledger, terminal observations, Claude Code fixture,
working directory and isolated configuration. The reviewer target has the
same adopted ID under both builds. Verify that both commands select the
same Team and Member. Use debug builds from the same Rust toolchain.

Warm each executable twice, then sample eight baseline/baseline pairs and
20 baseline/candidate pairs. Alternate the order of the A/B pairs and run
one CLI process at a time. Stop on failed invocation or mismatched identity.
Record milliseconds and nearest-rank p95. Compare paired overhead against
A/A spread and a 3 ms median or 5 ms p95 increase. The loopback results do
not include remote transport or desktop load.

## Conditions

Baseline `acb7080f7a898045650879220e3ffa7eb7e9b6b6` and candidate source
committed as `161d8453fe79e245746d7e465dfe8191795c91a8`. The candidate
binary was built before that commit from its code and fixture sources.
An Apple M5 Pro macOS 27.3 host with 18 logical CPUs ran both debug
builds under Rust 1.100.1, an isolated loopback Server and Worker, and a
standalone SQLite Ledger. The timing ran in the shared build and test
slot. The host reported a one-minute load of 5.66 before the run. CPU
frequency and unrelated background activity were not measured.

The [fixture](../../../apps/azami/tests/shared_entry_compat.rs) runs the
same enrolled reviewer seat on both binaries. Set
`AZAMI_TEST_STOCK_WINDOW_BASELINE` to the baseline executable and run
`stock_claude_round_trip_with_both_terminal_sources` with an isolated
stock Claude Code fixture. Measure through `team show`. JSON
comparison uses the returned Team ID and Member actor. The benchmark
reads only, and the fixture also verifies Team creation and delivery.

- Baseline executable SHA-256
  `7c4c301118cca8316202ad063893969f8771dd4ba3a18ae0dc6581b658fe4806`.
- Candidate executable SHA-256
  `bbe82623d6176509e223b72bdc65d9441e254109bd13c5a647b4d3fddbef136d`.
- [Raw samples](worker-target-resolution-latency.tsv), SHA-256
  `330299e1622e62a31a7b762ede56eebc4d3cfbfd24b058f3355d14bdc5c267c5`.

## Results

| Cohort | Completed pairs | First median / p95 (ms) | Second median / p95 (ms) | Paired delta median / p95 (ms) |
| --- | ---: | ---: | ---: | ---: |
| A/A | 8 of 8 | 17.21 / 18.74 | 17.54 / 17.87 | +0.08 / +0.49 |
| A/B | 20 of 20 | 18.50 / 19.37 | 18.10 / 19.07 | −0.12 / +0.81 |

The A/A delta ranged from −1.11 to +0.49 ms and the A/B delta from
−1.31 to +0.83 ms. Both measured A/B deltas were below their
preregistered regression thresholds. One earlier attempt stopped before
sampling because the assertion expected a flat status result. Correcting
it to read the existing context array produced the measured cohorts.

## Decision

Adopt the lookup for window identity. The observed latency difference
was below a millisecond at p95 within this fixture. The experiment does
not establish a speedup or quantify the managed child relay on a
different machine or a remote transport.

## Revisit conditions

Repeat the same Team show comparison with the managed Worker and
representative Server transport if the local lookup is a measurable
part of command latency. Use the same pair counts and thresholds.
