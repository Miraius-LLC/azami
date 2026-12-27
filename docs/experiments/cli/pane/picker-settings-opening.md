+++
date = "2026-12-27"
topic = "cli"
trial_kind = "latency"
title = "Keep Picker Settings reads out of the first list"
status = "Adopted"
reason = "Deferred Settings details stayed within the registered first-list timing tolerance."
revisit_when = "Repeat the same isolated overlay comparison when the first-list read or Settings scheduling changes."
+++

# Picker Settings opening

## Preregistration

Measure from opening the existing Herdr Picker plugin pane to the first frame
with both available fixture windows. The baseline is `be16b3e61`. A single
isolated Herdr host, SQLite Server, Worker, two available fixture windows,
and 80 columns stay fixed. Only the Picker executable varies. Use locked
debug builds, the monotonic clock, two warmups per build, six A/A pairs, and
ten A/B pairs with the first build flipped each pair. Close each overlay
before opening another. Keep aborted logs. A candidate slowdown within the
greater of 10 ms and twice the A/A median absolute difference meets the local
opening tolerance. One host and these samples leave small or rare effects
unresolved.

## Conditions

The timed path opened the linked Picker entrypoint in the same isolated
Herdr 0.9.5 on macOS 27.3 (Apple M5 Pro, 18 logical CPUs) using Rust 1.100.1,
the locked debug profile, and the test fixture feature on both binaries.
The headless area was 80×40 with the sidebar hidden. The CPU range was
unmeasured. The one-minute load at setup was 23.33 and other work remained
on the host. Openings ran serially under the shared slot. The clock started
before `herdr plugin pane open` and ended once both labelled available windows
appeared in the same overlay. The renderer is in
[`draw`](../../../../plugins/herdr/src/picker/terminal.rs#L581) and the loading
boundary is in [the popup session](../../../../plugins/herdr/src/picker/popup/screen.rs#L33).

| Build | Revision | SHA-256 |
| --- | --- | --- |
| Baseline | `be16b3e61cdd344b5221c1882cc07ccb2a76f8e4` | `e619529c624d8a963990913aa203266e1a29fb6281c79bf0461c3d043a828f16` |
| Candidate | `ed3c6633dd1e2ae56f810333c1e587f5ca3715c6` | `ff0f4cf45f55f26348d77fcdb753fbf75c9e82ac4b0f6023795bd059b86661ea` |

The first baseline preparation reused the candidate build directory and
failed to resolve the baseline Picker trait. It produced no timings. A
separate build directory resolved the failure. Three earlier visual fixture
attempts stopped before measurement at argument validation, matcher syntax,
and using the focused Actions key to change tabs. Their logs were retained.

## Results

| A/A range | Median absolute A/A difference | Baseline median | Candidate median | Median matched change | Matched range | Tolerance |
| --- | --- | --- | --- | --- | --- | --- |
| 128.172–142.765 ms | 2.985 ms | 134.587 ms | 129.500 ms | −1.241 ms | −9.870 to +7.889 ms | +10 ms |

All six A/A pairs and ten matched A/B pairs completed. The
[sample sequence](picker-settings-opening-samples.tsv) SHA-256 is
`cf9838c6ddb1114967f236ce059fb1039548e9b3ce8f4184f33a24b052a2e5af`. The visual captures use the same candidate with English and
Japanese at 140, 100, and 80 columns. Visual captures are excluded from
the opening samples.

## Decision

The candidate met the registered local opening tolerance. The A/A spread
and the positive matched changes leave a small effect uncertain. Machine
dependence outside this fixture remains unmeasured.

## Revisit conditions

Repeat the same overlay sequence if opening starts reading Worker or agent
status, or when investigating a repeatable first-list delay.
