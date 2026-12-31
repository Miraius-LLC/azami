+++
date = "2026-12-31"
topic = "cli"
trial_kind = "latency"
title = "Compare release-development CLI latency on loopback and remote HTTPS"
status = "On hold"
reason = "The newer build had a warm p95 of at most 15.848 ms across 34 loopback forms. Remote HTTPS needs a nearby repeat with a same-build control."
revisit_when = "Repeat the same 11 HTTPS forms on a nearby link with one Server, three 20-sample sweeps per build, and a same-build control."
+++

# Release-development CLI latency on loopback and remote HTTPS

## Preregistration

Time the wall-clock interval from starting the CLI to exit. Use
`apps/azami/src/main.rs:92` with the [everyday release fixture](../fixtures/everyday-release/)
for the isolated cohort. For HTTPS, use the 11 argv forms in the
[HTTPS summary](release-cli-https-summary.tsv) from the same seated terminal.
Record each form's initial invocation separately and retain failures and
missing observations. Alternate A/B order across rounds for the isolated
cohort and pair the two clients for each HTTPS observation.

Flag a loopback difference only if it exceeds 20 ms and the observed
same-form spread, with a consistent direction in both orders. For HTTPS,
use the larger of 100 ms and the comparable same-build sweep spread, with
a consistent direction in at least two of three sweeps. These were
screening criteria. The earlier [isolated screen](everyday-release-latency.md)
provides a variation reference. This run uses within-build splits and
repeated sweeps to assess variation, without a separate A/A run.

## Conditions

Both cohorts used optimized CLI builds produced with Rust 1.101.0.
A was development revision `0928495f2bf5ce6e7ef8a9a6c8499c3707650b6e`
and B was `3922c41379e4d7f79c23c67b15bb8a61936eac40`.
The CLI binary SHA-256 digests were
`3011660b2852cad1bf00b496c4eae7f1e7d591a899d8eabd03f408e82b6b5f87`
and `328e20406dc4b7f61a0c6d143244eb54138d6d7bd269aff755b4cea5a5fd8e89`,
respectively.

- **Isolated SQLite.** A quiet Apple silicon Mac ran the two arms serially.
  Each used a matching loopback HTTP Server, a separate disposable
  file-backed SQLite Ledger, and synthetic window observations. The larger
  history fixture had 11,800 Events. The file cache was left warm. The
  one-minute load was 1.29 at the start and 1.45 at the end.
- **Remote HTTPS.** An Apple silicon Mac ran both clients against the same
  HTTPS Server and PostgreSQL 19 Ledger. Standard output and error were
  discarded. The one-minute client load was 5.06 at the start and 5.08 at
  the end. On this distant route, reported median round trips ranged from
  about 23 to 52 ms, with a maximum of 144 ms. Server load and VM
  conditions were unverified. This compares clients on one Server.

## Results

All forms completed with zero failures and zero missing observations,
including the separately recorded first calls. Ranges are across form
summaries, or across form-and-sweep summaries for HTTPS, in milliseconds.

| Cohort | Build | Warm samples | p50 range | p95 range | Largest warm sample |
| --- | --- | ---: | ---: | ---: | ---: |
| Loopback | A | 680 (34 × 20) | 4.882–14.020 | 5.257–16.117 | 16.310 |
| Loopback | B | 680 (34 × 20) | 4.786–13.265 | 5.277–15.848 | 16.210 |
| Remote HTTPS | A | 660 (11 × 20 × 3) | 36.598–369.837 | 43.850–696.571 | 972.376 |
| Remote HTTPS | B | 660 (11 × 20 × 3) | 35.009–381.217 | 45.184–774.861 | 880.737 |

The largest absolute loopback difference across matched forms was 0.755 ms
for p50 and 1.144 ms for p95. The earlier screen's largest same-form
split-half p95 spread was 17.135 ms. Most HTTPS shifts fell within the
screening bounds or changed direction. The `pane list` p95 was 160–194 ms
lower in B in all three sweeps, beyond the screening bound. The distant
route varied substantially and had no separate same-build control, so this
is a signal to recheck on a nearby link before attributing it to the build.
Each sweep has 20 warm samples per form. The nearest-rank p99 equals the
maximum with that sample count, so the tails are descriptive.

### Evidence

- [Isolated per-form summary](release-cli-loopback-summary.tsv), SHA-256
  `2a3639c49c0d6f118418bee5cd1bd8b48413afb70e6c992f8ed141ec846d5d1b`.
- [HTTPS per-form and per-sweep summary](release-cli-https-summary.tsv),
  SHA-256 `8c770e10942746f6741c71771e265069d6d29d3d6764710e9cea519d75fd2ea7`.

The per-invocation journals, machine logs, and live seated configuration
are restricted. Authorized readers can request the originals from the
maintainers using the experiment link and these summary hashes. The
comparison table SHA-256 is
`4ca634a9bfaafe819e1a31c6e0e482552d8082a280736398a31be67533e20ec8`.

## Decision

Report the isolated latency as a result for build B under those conditions.
The loopback build differences were within ordinary measurement variation.
The remote HTTPS results describe the distant route. They do not establish
a build-wide gain or stand in for measurements on a nearby link. Machine
independence was not established.

## Revisit conditions

Repeat the same 11 forms over nearby HTTPS on one PostgreSQL Server, keep
the client and Server load comparable, and collect the same three sweeps
with a same-build control. Compare per-form p50 and p95 against the
registered spread criterion before claiming a build difference.
