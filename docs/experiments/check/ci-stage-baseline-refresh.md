+++
date = "2026-12-15"
topic = "check"
trial_kind = "ci-time"
title = "Refresh the develop CI stage baseline"
status = "In progress"
reason = "A read-only cohort was registered before retrieval."
+++

# Develop CI stage baseline refresh

## Preregistration

The first [Do 8 baseline](ci-stage-baseline-2026-12-15.md) and its timeout
follow-up are already on develop. Preserve both and measure a later cohort
before proposing CI changes. The question is whether the workspace check
still dominates the Rust job and where cache transfer and queue admission
contribute to elapsed time. The baseline is the existing workflows on the
selected pushes, observed from checkout `db96359f6735ef8300bbf1814f026a3d4eb59608`.
There is no implementation candidate.

- **CI sample:** the ten newest completed `push` runs for `develop` in
  `ci-develop.yml`, created at or before 2026-12-15 06:12:49 UTC.
  Use their latest completed attempt. Include every conclusion. Keep missing
  jobs, unavailable logs, and skipped steps visible, with no replacements.
  Runs already used in the initial baseline, if any, are labelled as overlap.
- **Primary metrics:** Rust job wall seconds and the workspace step's share
  of that wall in successful Rust jobs with both intervals. For waits report
  p50, p95 and p99 using nearest rank. Also report minima and maxima.
- **Secondary metrics:** creation to Rust job start as an admission proxy
  for attempt 1 only, docs job wall, each named Rust step, Cargo and nextest
  markers where available, cache outcome, transfer bytes and sccache counts.
  Transfers and nested durations are kept separate to avoid double counting.
  Keep timed failed or cancelled steps out of success summaries.
- **Local sample:** reuse the two already recorded attempts in
  `workspace-check-stage-profile.md` at `8d5af880b298c5b4982a49777bd9f81cd04a0aea`.
  Record admission wait and active check time separately. No new queue
  measurement or checks are needed to populate this cohort.
- **Entry points:** `.github/workflows/ci-develop.yml:17–49`,
  `.github/workflows/ci.yml:14–125`, and `.config/mise.toml` (`check:shared`).
  List runs with `gh run list --workflow ci-develop.yml --branch develop
  --event push --status completed --created '<=2026-12-15T06:12:49Z' --limit 10`.
  Fetch each attempt's Jobs API metadata and the Rust job log using read-only
  `gh` commands. Keep ID, checkout evidence, timings, cache counters and
  source SHA-256 in a sanitized sample file. Never publish full job logs.
- **Controls and stop:** no warm-ups, paired A/A, A/B, new CI, or changes
  to coverage. Hosted Ubuntu and the workflow name describe the target,
  while runner CPU, load, colocated activity, binary digests and cache state
  are unknown until observed. With ten historical samples, tails are
  descriptive. Any proposed optimization needs matched same-SHA A/A first.
  A candidate should reduce median total Rust job wall by at least 10%
  and exceed the observed A/A spread, with the same tests and required
  jobs. A cache proposal must also account for the next run.
