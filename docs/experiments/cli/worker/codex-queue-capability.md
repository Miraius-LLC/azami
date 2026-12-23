+++
date = "2026-12-24"
topic = "cli"
trial_kind = "latency"
title = "Reuse the Codex queue capability in a running Worker"
status = "Adopted"
reason = "Warm delivery started one instead of two Codex children with matched inputs and counted RPCs. Wall time stayed within A/A variation."
+++

# Codex queue capability probes

## Preregistration

The baseline is `f0ca1c9a`. Change only the Worker's executable capability
probe in `apps/worker/src/delivery.rs`. The probe currently runs
`codex queue --help` and requires successful exit with both `--thread` and
`--message` in UTF-8 output. Keep the provider and window checks, input
attempt, content, and receipt semantics. Keep the saved-environment service
diagnostic independent from the running Worker.

Use one PostgreSQL 19 container on loopback and a synthetic, seated, busy
stock Codex target. Keep the Server, sender CLI, fresh Ledger per cohort,
terminal observation, load, build profile, toolchain, fixture and 20
sequential unique Messages fixed. Change the Worker executable only.
Use one warm-up Message per cohort, then 20 samples. Run A/A, A/B, and B/A in
that order, with a fresh Worker for each side. A sample starts immediately
before the seated `message write`; record send exit and complete receipt of
the input by the fake Codex separately. Count Codex child modes, Codex
request/reply pairs, and attributed Server requests separately. Record
warm p50, p95 and p99 in milliseconds and describe the tails as descriptive.

Adopt if a known, unchanged native executable drops the warm help process
count from one per Delivery to zero, both sides deliver the exact body
once to the same conversation, and the input path and attributed RPC
counts agree. Claim a wall-time gain only if the matched median gain
exceeds the median absolute A/A paired difference. Reject a miss or duplicate
and stop on an unexpected route, failure, or uncontrolled resource
contention. Record all exclusions and preserve the observations.

## Conditions

| Caller | When the capability is checked |
| --- | --- |
| [Fenced offers](../../../../apps/worker/src/delivery.rs#L1263) | The session queue resolves the selected executable when the destination has no dedicated App Server. The subsequent thread check still runs where required. |
| [Direct Messages and reconciliation](../../../../apps/worker/src/delivery.rs#L1393) | The shared route resolves the executable when window observation yields no dedicated socket. |
| [Saved Worker service diagnostics](../../../../apps/azami/src/worker_service.rs#L1529) | The check uses the saved PATH, environment and working directory. It probes independently. |

[The shared resolver](../../../../apps/worker/src/delivery.rs#L2741) scans the
absolute PATH entries in order. A running Worker keeps one answer, keyed by
the selected path and its native image's device, inode, length,
modification time and change time. It checks identity around the cold probe
and shares the result across concurrent requests. An unknown identity
(including a launcher script) uses the per-call probe. A failed or cancelled
probe leaves the cache eligible for a later attempt.

A was built from the preregistration commit `9ebf120a` with production
sources identical to `f0ca1c9a`. B was built from `b8e6e31e` and also served
as the fixed Server and sender CLI. All were development-profile builds with
Rust 1.100.1 on a shared Apple M5 Pro arm64 host (18 physical cores, macOS
27.3). One disposable PostgreSQL 19.0 container ran in an aarch64 VM with
two CPUs and about 4.8 GiB of memory, reached through loopback. The shared
build slot ran one comparison at a time. Total host load averages were
12.04/13.41/15.49 before and 11.40/13.25/15.42 after the experiment.
Load from services outside the slot was unmeasured.

The
[fixture source](codex-queue-capability-fixture.rs) models native Codex with
a deterministic executable that implements `queue --help` and a busy
App Server turn. The opt-in
[comparison](../../../../apps/azami/tests/shared_entry_compat.rs#L11889)
seats a fake Herdr target, sends Messages through the CLI into PostgreSQL,
and confirms the complete body and Delivery ID at the expected thread.
Each Message records the child modes, three fixture-checked request/reply
pairs (`initialize`, `thread/turns/list`, and `turn/steer`) and the two
sender entries (`PrepareFormationEntry`, `ExecuteFormationEntry`). Idle Worker
traffic, SQL exchanges and Receipt confirmation time are outside those
counts. The fixture runs without Codex inference.

With a fresh PostgreSQL 19 test instance configured as in the
[development guide](../../../development.md#continuous-integration), build
the baseline on its own checkout with `cargo build --locked -p azami` and
preserve that executable. At the candidate checkout, run:

```sh
rustc --edition 2024 docs/experiments/cli/worker/codex-queue-capability-fixture.rs \
  -o /path/to/fixture-codex
export AZAMI_CODEX_PROBE_BASELINE=/path/to/baseline-azami
export AZAMI_CODEX_PROBE_FIXTURE=/path/to/fixture-codex
cargo nextest run --locked -p azami --test shared_entry_compat \
  --run-ignored only --no-capture -E 'test(=measure_codex_queue_capability)'
```

| Artifact | SHA-256 |
| --- | --- |
| Baseline executable | `3c48736d4b3d5503608d98a20c75e7ae0b35d8da145d81927323e141d7ac42a1` |
| Candidate executable | `80f8604e0595344bff266262b5d22b861c7faa244666d3a5fc5132012d4c3e3a` |
| Provider fixture executable | `ef0bef8c01c12a4f4aa80c83735fac7ca3a91b796029f644e527faa73cd3f038` |
| [Original sample rows](codex-queue-capability-samples.csv) | `988d99e220d7d0a0aa8da804b41b8e7a9b6f172c46fa9ec781f64dce3f3729aa` |

## Results

All 126 attempted Messages delivered one copy to the expected thread.
There were six cold warm-up rows and 120 valid warmed rows. There were no
exclusions beyond the preregistered warm-ups. Each cold Worker started one
help process. Every warm baseline Message started two Codex children (one
help, one App Server), and every warm candidate Message started one App
Server child. Both revisions had three Codex pairs and two sender entry
RPCs per Message.

Times are nearest-rank p50 / p95 / p99, in milliseconds, with descriptive
tails. The two A/B orders contribute 40 warm samples per revision.

| Cohort | Samples per side | Send exit A / B (ms) | Exact input A / B (ms) |
| --- | ---: | --- | --- |
| A/A | 20 | 41.597 / 54.130 / 55.027 · 32.272 / 39.381 / 40.573 | 45.034 / 57.201 / 58.958 · 34.999 / 42.146 / 43.413 |
| A/B and B/A pooled | 40 | 31.632 / 40.699 / 42.068 · 30.193 / 38.639 / 38.866 | 34.473 / 43.419 / 45.123 · 31.507 / 40.054 / 40.299 |

The paired median gains were 1.565 ms to send exit and 3.003 ms to exact
input. Both fell within A/A variation, whose median absolute paired
differences were 8.771 ms and 9.343 ms. The A/A exact-input ranges were
35.002–58.958 ms and 33.448–43.413 ms. The process reduction held across all
samples. Timing and the size of any real-machine gain are undetermined.

The replacement and concurrency regression passed. The deadline and
one-approved-thread regressions also passed. The comparison stopped each
Worker and Server, dropped the six fixture databases and removed its
disposable PostgreSQL container.

## Decision

Adopt the cache for the repeatable process reduction. The successful input
and counted RPC contracts matched for the fixture. The latency comparison
did not clear the preregistered gain threshold.

## Revisit conditions

Use the same seated Message, Worker and PostgreSQL fixture with 20 samples
per side to recheck process savings and latency after changes to the route.
