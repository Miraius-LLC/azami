+++
date = "2026-12-27"
topic = "cli"
trial_kind = "latency"
title = "Keep eager clap command construction"
status = "Declined"
reason = "The debug build's whole parsing interval was 0.559 ms median and 0.604 ms p95. The release construction interval was not measured."
revisit_when = "Reopen if a release probe of azami --json member show measures median eager construction at or above 1 ms. Require byte-for-byte English and Japanese help, diagnostics, and command inventory before adopting defer."
+++

# Keep eager clap command construction

## Preregistration

The decision concerned the first `azami_cli::command_definition()`
used by a successful `azami --json member show`
(`apps/cli/src/lib.rs:111,507–517` at `ab0369c1a`). The proposed
release probe would time eager construction and argument matching
separately on fresh processes. The threshold for prototyping deferred
construction was 1 ms median for eager construction. Any prototype
would have to preserve English and Japanese help, diagnostics, and
the full command inventory byte for byte.

## Conditions

The existing [Member show phase comparison](../cli/member-show-phases.md#argument-parsing-comparison)
compared debug binaries at `22d558284` and `7f1d5ab61` on native
Apple M5 Pro macOS 27.3 with Rust 1.100.1, isolated SQLite, one active CLI
at a time, and shared host load. The one-minute load values at the two
run starts were 18.38 and 19.93. The optimized debug path skipped
localized help construction on successful calls. There was no
`clap` defer candidate at `ab0369c1a`.

## Results

| Interval or comparison | Median / nearest-rank p95 |
| --- | ---: |
| Optimized debug build, whole argument parsing interval | 0.559 / 0.604 ms |
| Historical baseline debug build, paired A/A difference for whole parsing | 0.035 / 0.534 ms |
| Release build, eager clap construction | Not measured |
| Eager versus deferred clap construction | Not measured |

The existing comparison measured 40 calls per side after two warm-up
pairs, reversing execution order within successive pairs. The A/A
difference is from the historical debug baseline and describes the
entire parsing interval. It is not a noise estimate for isolated
release construction. See the [paired debug samples](../cli/fixtures/member-show-phases/evidence/parse-pairs.tsv),
SHA-256 `1c500388d15c36ced819854d579b88fab61ef1de200a2b0ceb1d554a6c2c6d84`.
No new binary, raw samples, or SHA-256 were produced for the release probe.

## Decision

Declined on 2026-12-27. Eager construction is contained in the timed
argument parsing interval, so the full debug interval bounds it in
those samples. That upper bound was enough to decide against the
defer prototype. The release interval itself remains unmeasured, and
the debug timing is specific to the measured host and build. Keep the
existing command construction and leave the proposed probe out of the
source tree. The experiment did not run.

## Revisit conditions

Reopen if a release probe of `azami --json member show` measures median
eager construction at or above 1 ms. Then compare eager and deferred
construction under matched conditions and retain byte-for-byte English
and Japanese help, diagnostics, and command inventory.
