+++
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Project only the selected direct window"
status = "Adopted"
reason = "A unique lookup projects one window. At 32 and 128 windows, paired median lookup cost fell by 9.361 and 38.186 microseconds."
+++

# Project only the selected direct window

## Preregistration

Baseline `eba5a3839`. Run isolated synthetic fixtures on a shared
physical Apple Silicon macOS machine using debug Rust test binaries,
one test at a time. Capture the toolchain, load, resource conditions,
fixture and binary digests at execution. Exclude warmups and preserve
failures separately.

Call `WorkerConnections::direct_window`
(`apps/server/src/workers/registry/direct.rs:376`) on a real registry
snapshot with 1, 32 and 128 observed windows. Compare warm baseline and
candidate with the same inputs, 100 samples per side and pane count in
each of A/A and A/B. Batch 50 calls in each sample to reduce timer noise.
Reverse pair order on alternate samples. Keep the projection and the
missing, duplicate, and stale outcomes equivalent. Adopt if a unique
lookup projects one window and at 32 panes or more improves median by
at least 2x outside the baseline spread. Report the saving in absolute
units and limit it to the lookup, without claiming command latency.

## Conditions

Physical Apple M5 Pro, macOS 27.3, rustc 1.101.0, debug server unit test,
one test thread on a shared host. The one-minute load was 29.12 for
the baseline run and 31.05 to 32.07 for the candidate run. CPU frequency
and per-core use were not recorded. The baseline run used the counted
fixture on top of the original lookup at `4f1615a77`. The candidate
run used `1c5e91c37`, binary SHA-256
`cba71c039ab2e5431b5157898d9ff0d6158d5cb84ab006f7f032b68466ea05ea`.
The baseline binary SHA-256 was
`68972124e77d3ed45a58b2a9e2958f9713985dbb4c15813e66aaf06947cfc949`.

Apply the [sampling patch](fixtures/single-direct-window-projection/probe.patch)
and run:

```sh
cargo test --locked -p azami-server --lib j28_single_window_samples -- --nocapture
```

The Registry uses a real snapshot with synthetic pane, window and
Claude session identifiers. It connects one Node with direct delivery
and observation capabilities. The timed lookup always targets the
first logical window. Hash map ordering is randomized. The baseline arm
uses the same bulk projection and uniqueness filter as the old lookup.
The baseline run verified this arm against the old lookup before the
candidate run paired it against the new lookup in the same process.
Projection counting adds a test-only increment per projected window.

## Results

Each cohort has 100 pairs of 50 lookups. Values are p50 / p95 / p99 in
µs per lookup, calculated from batch elapsed time. Tail estimates are
descriptive. Positive paired values indicate savings. All benchmark
lookups matched the expected projection.

| Windows | A/A saving (candidate run) | A/B before | A/B after | A/B paired saving | Projections before → after |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | -0.006 / 1.859 / 2.228 | 0.821 / 2.047 / 3.278 | 0.337 / 1.743 / 3.125 | 0.498 / 1.614 / 2.568 | 1 → 1 |
| 32 | -0.002 / 1.654 / 3.846 | 10.356 / 12.073 / 15.826 | 0.996 / 1.300 / 1.698 | 9.361 / 10.405 / 14.508 | 32 → 1 |
| 128 | 0.047 / 8.521 / 15.179 | 41.188 / 55.222 / 62.002 | 2.979 / 4.889 / 6.522 | 38.186 / 52.337 / 57.959 | 128 → 1 |

The baseline-run A/A p95 differences were 0.602, 1.907 and 9.782 µs
for 1, 32 and 128 panes. At 32 panes the count regression failed on
the baseline with 32 projections and passed with one. The candidate
also passed the checks for missing and duplicate windows, each with
zero projections, and rejected a snapshot from an older generation.

[Raw samples](fixtures/single-direct-window-projection/samples.tsv) SHA-256
`1255ece7af05e9bf6b33c9ea0ebe1066a1963d8f06859eea22f9a45a3caedd7e`.

## Decision

Check uniqueness using the borrowed observations and project only the
confirmed selection. Bulk and single-window reads share capability and
freshness checks, as well as owned-session and rebind projection.
The work count is independent of the machine. The wall-time saving is
small in absolute terms and depends on CPU, contention, and population.
These data do not establish an end-to-end latency change.

## Revisit conditions

Repeat with the same snapshots if the single-window path begins
building other windows or if lookup costs under concurrent observation
updates become relevant. Include lock wait and contention as separate
measurements.
