+++
date = "2026-12-30"
topic = "worker"
trial_kind = "latency"
title = "Measure Message arrival after Claude resumes in another terminal"
status = "On hold"
experiment = "Compare one matched pair using a real Claude process and a local model."
result = "The short Message entered the resumed conversation after 372 ms before the change and 274 ms after it. Each run observed one input."
reason = "One pair measured end-to-end arrival without establishing the order of observation and the SessionStart hook."
revisit_when = "Observe the resumed conversation before releasing SessionStart, then compare time from releasing the hook to the first exact Message body in repeated and alternating pairs."
+++

# Message arrival after Claude resumes in another terminal

## Preregistration

Measure monotonic time from invoking the ordinary-terminal fixture's
resume operation to the first exact Message body in the conversation.
Use one before run and one after run. The Member must reopen the same
conversation in a different terminal, receive the body exactly once,
and pass the shared Team check. An incomplete run gives no comparable
time. One pair cannot support a stable speed claim.

## Conditions

Both debug builds used `eba5a3839c2c41f9490555a54c30c19c030d6962`. The
before build reversed only `a3264d55f5cdd01e96abc8bd2670ed11a00c1e48`
in `apps/worker/src/claude/qualified/mod.rs` and
`apps/worker/src/claude/qualified/observation.rs`. The harness used
`task/write-while-closed` with the body `Resume check.` and one timing
probe in `tests/e2e/src/scenarios/task/write.rs`.

One macOS 27.3 arm64 laptop with an Apple M1 Max ran the isolated Server,
Worker, SQLite ledger and Claude Code 2.1.358 processes. Both runs used
ordinary pseudo-terminals, empty working directories and a loopback model.
Cache state, colocated activity and CPU load were not measured.

## Results

| Build | Resume to first input | Exact body count | Scene exit |
| --- | ---: | ---: | ---: |
| Before | 372 ms | 1 | 0 |
| After | 274 ms | 1 | 0 |

A/A spread was not measured. The full original logs are retained as
experiment artifacts. Their SHA-256 digests are:

| Original | SHA-256 |
| --- | --- |
| Before run | `3f66a64513a3a734c408bbb8740528fcccbc79543ed9eb720994dd7627a54c61` |
| After run | `f9ebede3de04af8c17e0194778b7092f0564edd4f9f0363f4a26d417459b1fec` |
| Common harness patch | `2c7ca05f833206b707be5a70e3ef53fb12e91baf36fc4ebdc2f67a4c7290e935` |
| Treatment patch | `70d3cdebcafada6437175e3211b49ace805f0ca13b9592fcb954d3e6064493e1` |

## Decision

The pair confirms delivery after resume for both builds. The size of the
latency effect and its machine dependence are undetermined. Neither run
established that the Worker observed the successor before SessionStart.

## Revisit conditions

Use the same resume operation and short Message. Hold SessionStart
until the resumed conversation is visible, and measure from hook release
to exact input. Collect repeated, alternating pairs and compare their
spread with the observed effect.
