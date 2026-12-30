+++
date = "2026-12-30"
topic = "herdr"
trial_kind = "latency"
title = "Picker startup file reads"
status = "On hold"
reason = "Moving the measured warm local reads after the draw saves at most 0.21 ms at p95 in the tested inputs."
revisit_when = "Repeat the paired measurement when a supported startup workload crosses the 1 ms p95 budget."
+++

# Picker startup file reads

## Preregistration

Baseline `eba5a3839`. Run isolated synthetic fixtures on a shared
physical Apple Silicon macOS machine using debug Rust test binaries,
one test at a time. Capture the toolchain, load, resource conditions,
fixture and binary digests at execution. Exclude warmups and preserve
failures separately.

Use the startup readers in `plugins/herdr/src/picker/popup.rs:1456`
and the application Formation parser. Measure warm local regular files:
a configured shortcut and no Formation, then the same shortcut with a
two-role and a 25-role Formation. Run 100 warm pairs per input after 10
warmups, reverse pair order on alternate samples, and report median and
p95. A/A checks repeatability. A/B compares the synchronous work with
moving that work past the first draw in the harness, leaving the eventual
parsed content equal. This measures only the startup segment. Keep the
current layout if the absolute p95 saving is below 1 ms in every cohort;
reopen for a representative workload above that budget. No cold-cache,
network-mounted filesystem or first-frame latency claim.

## Conditions

Physical Apple M5 Pro, macOS 27.3, rustc 1.101.0, debug test binary,
one test thread, warm local files, shared host. The one-minute loads
before and after the configured run were 16.35 and 15.36. Core frequency
and per-core use were not recorded. Source was the baseline with the
[probe patch](fixtures/picker-startup-file-reads/probe.patch) applied.
The test binary SHA-256 was
`328b7bae2f10e51a58f259f7b5c3f67e6ada3b4140ab85789667a3c2076deac7`.
There is no product candidate revision. Both sides ran in the same
binary. Apply the probe patch and run:

```sh
export HERDR_CONFIG_PATH="$PWD/docs/experiments/herdr/fixtures/picker-startup-file-reads/herdr.toml"
cargo test --locked -p azami --bin azami j28_picker_startup_samples -- --nocapture
```

The test builds the Formation in a temporary directory with the named
number of roles. Zero roles means the file is absent. Each pair uses the
same shortcut file and Formation. The second side of A/B measures the
segment with the reads deferred, then performs the same reads beyond the
stopwatch. It does not draw a frame or test async scheduling.

## Results

Values are p50 / p95 / p99 in µs, with 100 pairs per input and comparison.
The positive difference is the time saved by side B. Tail estimates are
descriptive. All calls produced the expected success or missing file.

| Roles | A/A saving | A/B current reads | A/B deferred segment | A/B saving |
| ---: | ---: | ---: | ---: | ---: |
| 0 | -0.17 / 3.04 / 17.29 | 22.38 / 37.79 / 57.96 | 0.00 / 0.04 / 0.08 | 22.38 / 37.75 / 57.96 |
| 2 | 0.00 / 44.25 / 88.29 | 57.75 / 84.83 / 115.04 | 0.04 / 0.04 / 0.04 | 57.71 / 84.79 / 115.00 |
| 25 | 0.13 / 28.83 / 51.29 | 173.50 / 205.25 / 233.67 | 0.00 / 0.04 / 0.08 | 173.50 / 205.12 / 233.62 |

- [Configured shortcut input](fixtures/picker-startup-file-reads/herdr.toml)
  SHA-256 `5584261c0c148c612a57a6f2c261160b2bbd8bbf35f9c07313a303b787cc25c7`
- [Configured samples](fixtures/picker-startup-file-reads/samples.tsv)
  SHA-256 `c44f26f9cfcd8b5fd051747e840a545e1dab154c1ec4df922070cdd35e04ad4e`
- [Initial samples without a matching shortcut](fixtures/picker-startup-file-reads/no-shortcut-samples.tsv)
  SHA-256 `3ddae14809646b3a82b7b4e5811a21f2d742fc2ace1a4f6139a083c6608a3848`. The initial TOML used
  `[keybindings]` with `open_picker = "prefix+f"`. The reader returned an
  empty shortcut list. This cohort was replaced for the decision.

## Decision

Keep the current startup. The largest measured p95 saving is about
0.21 ms, below the 1 ms budget. The observed latency depends on the
machine and local filesystem. These data do not establish latency on
cold or remote filesystems or time to the first frame.

## Revisit conditions

Repeat the paired test beginning at the same startup readers with a
representative supported input when the p95 attributable to those reads
exceeds 1 ms. Include a first-frame measurement if moving them after the
draw is proposed.
