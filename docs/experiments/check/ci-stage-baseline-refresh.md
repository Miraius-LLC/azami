+++
date = "2026-12-15"
topic = "check"
trial_kind = "ci-time"
title = "Refresh the develop CI stage baseline"
status = "On hold"
result = "Seven successful Rust jobs took 235–347 s. The workspace step took 172–282 s, or 72.6–81.3% of Rust job wall."
reason = "The workspace check took the largest share of wall time in the seven observed successful Rust jobs. Differences in checkouts, tools and caches prevent a causal comparison."
revisit_when = "Measure same-SHA A/A with fixed coverage, then require the candidate's median Rust job wall reduction to clear both 10% and the measured A/A spread."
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

## Conditions

Retrieved on 2026-12-15. The GitHub run list returned ten eligible pushes,
created between December 14 19:44:21 and December 15 05:50:50 UTC. The latest
attempts all ended before the cutoff. Each logged checkout SHA matched its
push SHA. There is no overlap with the first six-run baseline. Four runs
overlap the separate timeout follow-up, including the cancellation.
Attempt 1 of the one retried push is preserved as context outside the ten.

The Rust jobs used GitHub-hosted Ubuntu 26.04 x64, PostgreSQL 19, the
CI nextest profile, and compiler caching with incremental builds disabled.
The earlier runs used sccache 0.20.1 and the two newest used 0.21.0,
with corresponding cache-key namespaces. The successful normal suites
ran 837–891 tests and skipped 36–38. PostgreSQL suites passed 28–29 tests.
Hosted CPU range, load, and colocated activity were not recorded.
Binary digests were not measured. Variation across checkouts, cache state,
and test inventory makes this machine- and workload-dependent. A/A spread,
A/B effect, and controlled effect of a cache hit are not measured.

The existing local profile used Apple Silicon macOS 27.2.1 on an 18-logical-CPU
machine, APFS, Rust 1.100.1, eight Cargo jobs and eight nextest workers.
The completed sample started with an empty target and warm dependency caches
at checkout `9ff66efc33bd0ae848bc7a363479b0de1d25810a`, with concurrent
activity and one-minute load 7.25 before and 5.30 after. It excluded
PostgreSQL. Its queue and resource conditions differ from hosted CI.

## Results

### Workflow wall and scheduling

Job and step durations use whole-second GitHub timestamps. The admission
proxy starts at workflow creation and includes scheduling and runner
admission. It excludes retry attempt 2, whose creation timestamp belongs
to the original attempt. The docs job overlaps Rust and is not added to
Rust job wall. The workspace share is calculated per run.

| Metric | n | Min–max | p50 | p95 | p99 |
| --- | ---: | ---: | ---: | ---: | ---: |
| First-attempt CI admission proxy (s, all primary conclusions) | 9 | 3–4 | 4 | 4 | 4 |
| Successful Rust job wall (s) | 7 | 235–347 | 271 | 347 | 347 |
| Successful docs job wall in the same runs (s) | 7 | 12–20 | 14 | 20 | 20 |
| Successful workspace step wall (s) | 7 | 172–282 | 199 | 282 | 282 |
| Workspace step share of successful Rust job wall (%) | 7 | 72.6–81.3 | 73.4 | 81.3 | 81.3 |

Tails use nearest rank and are descriptive at these sample sizes.

| Run | Attempt | Checkout prefix | Rust result | Rust wall (s) | Workspace (s) | Compiler restore |
| --- | ---: | --- | --- | ---: | ---: | --- |
| [49474292585](https://github.com/Miraius-LLC/azami/actions/runs/49474292585) | 2 | `db96359f` | Success | 245 | 186 | Fallback |
| [49473230088](https://github.com/Miraius-LLC/azami/actions/runs/49473230088) | 1 | `caaae907` | Success | 347 | 282 | Miss |
| [49434593246](https://github.com/Miraius-LLC/azami/actions/runs/49434593246) | 1 | `99277feb` | Success | 252 | 183 | Fallback |
| [49431134484](https://github.com/Miraius-LLC/azami/actions/runs/49431134484) | 1 | `10e93e2c` | Success | 235 | 172 | Fallback |
| [49425473535](https://github.com/Miraius-LLC/azami/actions/runs/49425473535) | 1 | `16343da0` | Success | 273 | 199 | Fallback |
| [49423204086](https://github.com/Miraius-LLC/azami/actions/runs/49423204086) | 1 | `ad501e97` | Success | 295 | 226 | Fallback |
| [49417617637](https://github.com/Miraius-LLC/azami/actions/runs/49417617637) | 1 | `b92e5a91` | Failure | 262 | 203 | Fallback |
| [49414056587](https://github.com/Miraius-LLC/azami/actions/runs/49414056587) | 1 | `373dec95` | Failure | 255 | 191 | Fallback |
| [49377608522](https://github.com/Miraius-LLC/azami/actions/runs/49377608522) | 1 | `522037d0` | Cancelled | 928 | 489 | Fallback |
| [49376196939](https://github.com/Miraius-LLC/azami/actions/runs/49376196939) | 1 | `04a9cca9` | Success | 271 | 199 | Fallback |

The two failed runs each stopped after one nextest failure with 258 of
841 listed tests not run. In the cancelled job, nextest failed and left
770 of 841 unexecuted, and the runner spent 152 s inside its container
cleanup step. See the [timeout diagnosis](ci-stage-baseline-2026-12-15.md#rust-job-timeout-follow-up)
for the separate Docker trace. The captured 928 s is observed elapsed
job time. The hypothetical uncancelled duration is not measurable.
The earlier attempt of 49474292585 failed at 165 s Rust wall, including
123 s of workspace time, with 776 of 891 tests unexecuted. It is omitted
from success statistics and the registered ten-run cohort.

### Stage timing and cache use

| Rust job step across success cases | n | Wall range (s) | p50 (s) |
| --- | ---: | ---: | ---: |
| Set up job | 7 | 1–2 | 2 |
| Initialize containers | 7 | 8–12 | 10 |
| Checkout | 7 | 1–4 | 1 |
| mise setup | 7 | 3–7 | 4 |
| Cargo dependency cache | 7 | 11–14 | 13 |
| Workflow lint / dist installation | 7 | 0 / 1–2 | 0 / 1 |
| Release workflow verification | 7 | 11–15 | 13 |
| sccache installation | 7 | 0–2 | 1 |
| Compiler cache restore step, including the miss | 7 | 1–11 | 10 |
| Isolated PostgreSQL fixture preparation for CLI and report tests | 4 | 0–2 | 0 |
| Isolated PostgreSQL fixture preparation for report tests (earlier step name) | 3 | 1–1 | 1 |
| Workspace check | 7 | 172–282 | 199 |
| Compiler cache save | 7 | 4–7 | 5 |
| Post-job Cargo cache step | 7 | 0–6 | 0 |
| Stop containers | 7 | 0–1 | 0 |

Post-mise, post-checkout and completion were each 0–1 s. The separate
advisory step was skipped on these pushes because it is schedule-only
(`.github/workflows/ci.yml:124–126`). Sub-second work can round to zero.
Logged successful workspace markers, across seven runs, show PostgreSQL
target preflight compilation at 10.45–35.78 s, Clippy's Cargo marker at
23.26–53.14 s, normal nextest build at 51.81–80 s, normal suite execution
at 38.470–56.540 s, and PostgreSQL suite execution at 14.303–16.420 s.
The final doctest Cargo marker was 0.13–0.16 s. Markers describe their
own reported intervals and are not additive stage walls. Cargo markers
can include work besides compilation. Rustfmt, standalone help build
and doctest execution wall were not measured individually.

Of the seven successful Rust jobs, six used a fallback compiler archive,
one missed and none had an exact hit. The six downloaded archives ranged
from 650,137,050 to 1,062,459,653 bytes. Their sccache hit share
(hits divided by hits plus misses) was 87.5–92.4%. The cache-miss run
49473230088 had 48 hits and 1,026 misses and also missed the separate
mise cache. That was the first observed success in the new sccache
namespace. All seven saved a compiler archive. Compiler upload bytes
were not measured. Cargo dependency cache hit in all seven, downloading
129,277,454–129,476,088 bytes. mise cache hit in six, downloading
151,444,887–151,529,621 bytes. The three unsuccessful primary jobs
skipped compiler save. Archive reuse by a subsequent different checkout
does not establish savings from changing cache keys or eviction policy.

### Local queue and active time

The existing local source records one completed sample with **842.694 s
of admission wait** followed by **366.081 s of active check**, exit 0.
It also records a 1,936 s queue attempt that returned its slot during a quiet
interval without starting a check. Across these two observed wait intervals,
p50/p95/p99 are 842.694/1,936/1,936 s. The second observation is a stopped
attempt, so the two values do not estimate a typical completed queue wait.
The sole completed active check spent 200.468 s in nextest (54.8% of active
time), including 84.391 s of suite execution. Command surface took 86.594 s,
including 83.621 s of help build. Clippy took 58.343 s. See the original for
the full phase inventory. GitHub admission and local queue waits reflect
different workloads and are kept separate.

### Originals and cleanup

[Sanitized CI samples](ci-stage-baseline-refresh.jsonl) SHA-256
`74d0bc0c580ab538e35dbe6bf2e95398399a77a2b61215f87337e088d7d358b6`.
The eleven rows retain the Jobs API step times, selections, checkout
markers, cache categories, and source hashes. Use the registered listing
and `gh api /repos/Miraius-LLC/azami/actions/runs/RUN/attempts/ATTEMPT/jobs?per_page=100`
and `gh run view RUN --attempt ATTEMPT --job JOB --log` to retrieve the
originals, subject to GitHub retention. Extract compiler restore type from
the restored key suffix versus the logged checkout, archive bytes from
logged size marks, and compiler counters and test summaries from their
labelled log lines. Use timestamps to identify steps when gh labels log lines
`UNKNOWN STEP`. All selected jobs and logs were readable. Fields without
original markers remain null or are labelled not measured. The raw cohort
response SHA-256 is
`7a07573086b89962ab5ee39c296ee1090d7bba4f11f1ed30480683f2d9a4f273`.

The [local profile](https://github.com/Miraius-LLC/azami/blob/8d5af880b298c5b4982a49777bd9f81cd04a0aea/docs/experiments/check/workspace-check-stage-profile.md)
has SHA-256 `2a8e7cce66ddbe8494a92bdb94f72b299aab620017c7b02b24ec88087692325c`.
Its restricted original completed log has SHA-256
`9d6ec056944dbe3a839d1167916d054ede561584763b73b98f15020a514afc11`.
Authorized readers can use the access instructions in the local profile.
Evidence collection started no workflows, checks, listeners or fixtures.
Private temporary downloads were kept out of Git. The publishable evidence
and source references are tracked with this record.

## Decision

**On hold.** This is an additional baseline. First try a matched comparison
that reduces duplicate workspace builds while preserving command-surface,
Clippy, nextest, PostgreSQL and doctest coverage. Focus on the help binary
build and the normal nextest build before test execution. Keep cache
restore and save as measured boundaries, including the next run if the
candidate changes the compiler cache policy. Do not use the 347 s miss
as a savings estimate.

Defer splitting or sharding the Rust job and separating PostgreSQL.
The normal build is the largest individual logged build marker, and
job duplication could charge setup and compilation twice. Defer cache
size or key changes until recurring misses and end-to-end impact are
measured. Defer changing PostgreSQL shutdown or the job timeout from the
one cancellation. The retained diagnosis identifies Docker force-removal
and cannot show that a PostgreSQL shutdown change would resolve it.

## Revisit conditions

Pin a checkout, runner class, existing develop CI entry point, cache state,
test inventory and coverage for at least five same-SHA A/A pairs before
trying a candidate. Alternate A/B pair order where the setup allows it.
Reopen an optimization when the median total Rust job wall is at least
10% lower and the gain exceeds the observed matched A/A spread, with
all existing gates and failure signals preserved. For cache changes, include
one controlled cold-to-following-run sequence per side. Reopen the
cancellation diagnosis if Docker force-removal repeats under comparable
fixtures with daemon and host I/O evidence. For local follow-up, use
`mise run check:shared` with matched target state and report admission
and active time separately.
