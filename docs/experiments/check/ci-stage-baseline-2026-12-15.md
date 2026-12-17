+++
[[trials]]
date = "2026-12-15"
topic = "check"
trial_kind = "ci-time"
title = "Baseline the existing CI and local workspace check stages"
status = "On hold"
result = "Six develop pushes took 259–309 s in Rust, including a 142–226 s workspace step. Compiler cache save ranged from 5 to 69 s. A recorded local check waited 842.694 s and ran for 366.081 s."
reason = "The baseline distinguishes admission, compilation, test execution and cache transfer. Different commits and conditions prevent a paired estimate of any change."
revisit_when = "Compare a matched candidate only after measuring same-SHA A/A spread for the complete required check."
anchor = "preregistration"

[[trials]]
date = "2026-12-15"
topic = "check"
trial_kind = "diagnosis"
title = "Diagnose the Rust job timeout during Docker cleanup"
status = "On hold"
result = "Three green jobs had 605–629 s of headroom. The cancelled job spent 151.937 s in Docker force-removal."
reason = "The runner trace places the delay in force-removal. A PostgreSQL shutdown change has no measured benefit."
revisit_when = "If force-removal recurs, collect Docker daemon and host I/O evidence before testing a shutdown change."
anchor = "rust-job-timeout-follow-up"
+++

# CI and workspace check stage baseline

**Date:** 2026-12-15. **Researcher:** member-8. This records Do 8 of the
whole-system review and follows the independent CI audits by members 4 and 8.

## Preregistration

The question is where existing contributor wait and active check time go
before any change. Primary metrics are Rust job wall time and workflow
creation to Rust job start. Secondary metrics are chronological step wall,
workspace active time, build markers, suite execution, cache bytes and
counters. For local checks keep admission wait and active duration separate.
The target entry points are `.github/workflows/ci-develop.yml:17–49`,
`.github/workflows/ci.yml:14–124`, and `.config/mise.toml:23–39` with
`xtask/src/main.rs:89–106`.

Use the six develop pushes frozen by audit A, in newest-first order:
49333966758, 49324493823, 49317181846, 49311456795, 49296103593, 49288316194.
Audit B supplies comparison context: 49281619079, cold schedule 49229520166,
and early failure 49255860995. Those three are reported separately and do not
change the primary cohort. For each, use existing `gh run view ID --json
attempt,createdAt,updatedAt,headSha,event,conclusion,jobs`, then read the Rust
job with `gh run view ID --job JOB_ID --log`. Use the logged checkout SHA,
even when the run metadata differs. Extract only allowlisted durations,
build markers, checkout SHAs, cache outcomes and numerical counts into the
public evidence. Preserve the source run and job IDs and checksums. Read the
recorded local baseline in the separate experiment at `8d5af88`. Do not
enqueue a new local check, rerun Actions, or dispatch a workflow.

One existing run or recorded local invocation is one sample. The primary
cohort has six historical observations, no warm-ups, no paired same-SHA A/A
and no A/B. Review up to nine existing Actions runs and one local record.
Keep failed or interrupted cases with their exit and missing stages.
Mark an unavailable field explicitly and do not substitute an unregistered
run. Do not infer that checkout, cache, runner or test inventory were fixed.
No adoption criterion applies to a baseline with no candidate. A future
comparison would require matching workloads and coverage and a speed gain
beyond its preregistered A/A spread after accounting for cache transfer.

## Conditions

Read on 2026-12-15 at `16710fc074904dc78c0eca5ce57a4614524c7282`.
All six primary runs were existing successful develop pushes at different
commits. The Rust job uses GitHub-hosted Ubuntu Linux, PostgreSQL 19 and the
CI nextest profile. The latest runner image was Ubuntu 26.04, as recorded
by audit A. Hosted CPU range, load and competing work were not recorded by
this audit. Workspace commands use sccache with incremental compilation
disabled. All six restored a fallback compiler archive. Release workflow
verification precedes compiler restore. See `.github/workflows/ci.yml:14–63,
87–121`. Binary digests were not recorded in the Actions evidence.

For the local record, the baseline is
`9ff66efc33bd0ae848bc7a363479b0de1d25810a`, initially empty target with warm
dependency caches, Apple Silicon macOS 27.2.1, 18 logical CPUs, APFS,
Rust 1.100.1, dev `debug = 1`, nextest 0.9.152, 8 Cargo jobs and 8 nextest
workers as recorded by the queue. Other workloads were present. Recorded
one-minute load was 7.25 before and 5.30 after. Timing probes were the only
check instrumentation. PostgreSQL was outside that run. These conditions
differ from CI even for the same checkout SHA.

## Results

### Workflows and transfers

All times are seconds. Queue is workflow creation to Rust job start, a
proxy for scheduling and runner admission. Job wall includes setup and
cleanup. Workspace is the workflow's reported elapsed time for the check
command, which may differ from the outer step wall. Docs overlapped Rust in
all six cases. The exact timestamps, actual full checkout and both jobs'
complete step lists are in the evidence file.

| Run | Actual checkout prefix | Queue proxy | Docs job | Rust job | Workspace | Compiler restore / save | Compiler hits / misses |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 49333966758 | `16710fc0` | 3 | 15 | 259 | 193 | 9 / 6 | 970 / 111 |
| 49324493823 | `c402ac54` | 3 | 16 | 309 | 226 | 11 / 6 | 983 / 97 |
| 49317181846 | `6f1ec9f5` | 3 | 14 | 259 | 185 | 14 / 6 | 998 / 82 |
| 49311456795 | `da2100ef` | 4 | 14 | 282 | 142 | 16 / 69 | 998 / 82 |
| 49296103593 | `c22db580` | 4 | 12 | 268 | 150 | 14 / 50 | 994 / 86 |
| 49288316194 | `9ff66efc` | 3 | 12 | 260 | 198 | 7 / 5 | 998 / 82 |

| Metric (six completed push jobs) | Range | Median | p95 / p99 |
| --- | ---: | ---: | ---: |
| Creation to Rust job start | 3–4 | 3 | 4 / 4 |
| Rust job wall | 259–309 | 264 | 309 / 309 |
| Workspace command | 142–226 | 189 | 226 / 226 |
| Compiler restore | 7–16 | 12.5 | 16 / 16 |
| Compiler save | 5–69 | 6 | 69 / 69 |

Tail values use nearest rank and are descriptive at this sample size.
GitHub step times are whole seconds. Successful run coverage varied from
808 to 830 normal nextest passes, with 35 skips and 27 PostgreSQL passes
per run. sccache logged 1,516–1,517 requests, 1,094–1,095 executed requests
and 414 non-cacheable calls per run. The hit share over hits plus misses
was 89.7–92.4%. The logged compiler downloads were 1,052,286,217–
1,058,252,554 bytes. The tool archive was 151,444,887 bytes and the Cargo
dependency archive was 129,466,660–129,467,860 bytes. The evidence records
observed archive byte lines in order, deduplicating repeated byte markers.
Compiler upload bytes were not measured. The 50 s and 69 s save steps
occurred on the two shortest workspace checks. This does not estimate the
effect of a different save policy on the following run.

| Context run outside the primary sample | Evidence |
| --- | --- |
| 49281619079 | Actual SHA `5d9f8062`. Fallback. 193 s Rust job, 138 s workspace, 996 hits / 84 misses. |
| 49229520166 | Scheduled metadata SHA `40a25fab`, actual checkout `6beb0aa3`. No restored compiler archive, 55 hits / 939 misses, 263 s Rust job and 209 s workspace. Different invocation and test inventory. |
| 49255860995 | Actual SHA `f153dab7`. Fallback. The normal suite stopped after one failure, 114 s workspace and exit 1. Compiler save and later workspace stages were skipped. |

### Stage wall and build markers

The figures and OpenSpec span below starts at command-surface completion
and ends at OpenSpec totals. The timestamp spans can include intervening
work. Cargo markers describe the command's reported build profile time,
not a pure linker or compiler measurement. Suite execution is reported
separately. The exact sequential markers for each run are retained.

| Stage | Latest run 49333966758 | Six-run observation |
| --- | ---: | --- |
| Runner initializes PostgreSQL service | 11 | 8–11 |
| Checkout / mise / Rust dependency cache | 1 / 3 / 10 | Full steps in evidence |
| Workflow lint / release tool install / workflow verification | 0 / 1 / 12 | Verification 11–17, before compiler cache |
| Install sccache / restore / prepare PG fixtures | 1 / 9 / 1 | Restore 7–16; fixture preparation 0–1 |
| PostgreSQL target preflight build / execution | 11.64 / 0.005 | Build 11.64–25.01 |
| Policy and command surface, including help build | 31.38 combined | Preflight summary to command-surface marker; no standalone help build timer in CI |
| Figures and OpenSpec | 0.82 combined | 51 validations passed in latest run |
| Rustfmt | Not measured separately | No timestamp boundary |
| Clippy Cargo build marker | 26.74 | 19.59–32.42 |
| Normal nextest build / suite | 54.61 / 47.241 | 39.38–69 build; 28.644–47.241 suite |
| PostgreSQL adapter / suite within it | 16.925 / 15.160 | 14.948–18.209 adapter, including inventories |
| Doctest Cargo marker | 0.13 | 0.13–0.21, not whole stage wall |
| Compiler save / post-job Cargo cache | 6 / 5 | Save 5–69; post-job Cargo cache 0–12 |

These boundaries follow the existing order in `xtask/src/main.rs:89–106,
219–238,343–383` and the nested help build in
`xtask/src/command_surface.rs:403–428`. They are not a sum of independent
durations. In particular the PostgreSQL suite is part of the adapter timer.

### Existing local queue and phase result

The local source is `docs/experiments/check/workspace-check-stage-profile.md`
at `8d5af880b298c5b4982a49777bd9f81cd04a0aea`. It recorded two queue
requests, one returned after 1,936 s during a quiet interval with no check
started. The second waited **842.694 s** and the check itself took
**366.081 s** with exit 0. Nextest passed 835 and skipped 38.

| Local stage | Wall (s) |
| --- | ---: |
| Queue wait for completed sample | 842.694 |
| Active check total | 366.081 |
| Launcher / xtask and unattributed work | 16.201 |
| Workspace metadata and policy | 0.055 |
| Command surface | 86.594, including help binary build 83.621 |
| Figures / OpenSpec / rustfmt | 0.013 / 0.611 / 0.682 |
| Clippy | 58.343 |
| Nextest | 200.468, including suite execution 84.391 |
| Doc tests | 3.115 |

### Originals

[Sanitized Actions evidence](ci-stage-baseline-2026-12-15.jsonl), SHA-256
`174c35a9c44c718bde4e047a90b8c1153e0eef5ecb69f2c688675ca81cf21a4d`.
The nine rows include per-run source output hashes, run/job IDs, metadata
and actual checkout SHAs, step times, selected original log markers and
cache counters. Retrieve the original logs with the preregistered `gh`
commands, subject to GitHub retention and access. Full logs are not
tracked. Initial extraction found `UNKNOWN STEP` instead of labelled
checkout lines. Extraction was corrected to the standalone full-SHA
marker and verified against the expected checkout for push runs; the
schedule mismatch was retained.

The local source Markdown SHA-256 is
`2a8e7cce66ddbe8494a92bdb94f72b299aab620017c7b02b24ec88087692325c`.
Its restricted artifact is `slow-tests-9ff66ef`, with original completed
log SHA-256
`9d6ec056944dbe3a839d1167916d054ede561584763b73b98f15020a514afc11`.
The original report contains the remaining hashes and access instructions.

## Decision

**On hold.** Six primary CI observations and three context runs were
available; one context run ended early and is excluded from success
summaries. One local observation completed and one earlier queue request
did not start a check. A/A spread and A/B effect are not measured and
there is no candidate. Observed totals depend on checkout, cache, workload
and machine conditions. This evidence identifies expensive boundaries
without quantifying savings from any change. No workflows, local checks
or queue requests were started for this record.

## Revisit conditions

For a proposed change, pin a checkout and keep the required job and test
inventory, PostgreSQL fixture coverage, runner class and cache state
comparable. Measure same-SHA A/A for the whole required workflow, including
cache transfer and the following run where relevant. Preregister the
minimum useful wall improvement beyond that spread. Use job and suite
markers to explain the result, with queue time reported separately.
For local follow-up, use the approved shared queue and the same
`mise run check` entry point with matched target state and coverage.

## Rust job timeout follow-up

### Follow-up preregistration

**Date:** 2026-12-15. **Researcher:** member-8. Compare the reported
cancellation (49377608522) with the three newest successful develop pushes
returned by the run listing at selection (49425473535, 49423204086, and
49376196939). This is a retrospective diagnosis with one selected failure
and three successes. The original CI timing baseline cohort remains fixed.

Use GitHub's Rust job and step timestamps for total wall time, creation to
job start, signed headroom against 900 s, time remaining when workspace
checks end, and the duration of all post-workspace steps. Preserve the
allowlisted records and source hashes. Check the incident job log for the
workspace result, cancellation notice, and timestamps for the runner's
individual cleanup commands. Distinguish the named cleanup step from the
full interval after failure. Treat cancellation as censored where the logs
do not establish what an unfinished operation would have taken.

Keep the 15-minute limit. Consider a small workflow change only if the
trace identifies controllable work, the change preserves the original
check result and fixture coverage, and the operation does not add a
second unbounded cleanup wait. This diagnosis uses existing runs only.
It cannot establish savings from an untried change. A future timing
comparison must match the cache and checkout, include a failure case,
and measure total wall time as well as the affected step.

### Follow-up results

All four Rust jobs used runner 2.338.2 and reported fallback compiler
caches. The observed checkout matched each push SHA. Queue time was 4 s
for each job. Job and step walls below use Actions API timestamps rounded
to whole seconds. The Docker removals use the first invocation and the
matching response line in the runner log, rounded to milliseconds. The
archive interval starts at the download-complete marker and ends at the
restore-success marker.

| Rust step or interval (s) | [Incident][timeout-incident] `522037d` | [Green][timeout-green-1] `16343da` | [Green][timeout-green-2] `ad501e9` | [Green][timeout-green-3] `04a9cca` |
| --- | ---: | ---: | ---: | ---: |
| Runner setup / container initialization | 2 / 10 | 2 / 10 | 1 / 11 | 2 / 12 |
| Checkout / mise / Cargo cache restore | 1 / 3 / 16 | 1 / 4 / 12 | 2 / 4 / 13 | 1 / 4 / 13 |
| Workflow lint / dist install / release verification | 0 / 1 / 25 | 0 / 1 / 14 | 0 / 1 / 14 | 0 / 2 / 15 |
| sccache install / compiler cache restore | 13 / 135 | 1 / 10 | 0 / 11 | 1 / 10 |
| Compiler download complete to restore success | 125.456 | 1.914 | 1.452 | 1.626 |
| Prepare PostgreSQL fixture databases | 65 | 1 | 1 | 1 |
| Workspace checks | 489, exit 1 | 199 | 226 | 199 |
| Compiler cache save / post Cargo cache | skipped / skipped | 6 / 6 | 5 / 0 | 7 / 0 |
| Post mise / post checkout | 0 / 14 | 1 / 0 | 1 / 0 | 0 / 0 |
| Runner's Stop containers step | 152 | 0 | 0 | 1 |
| Docker force-removal within that step | 151.937 | 0.186 | 0.260 | 0.175 |
| All time after workspace step | 168 | 17 | 10 | 11 |
| **Job wall** | **928** | **273** | **295** | **271** |
| Time remaining at workspace completion | 140 | 644 | 615 | 640 |
| **Headroom at job completion (900 − wall)** | **−28** | **627** | **605** | **629** |

[timeout-incident]: https://github.com/Miraius-LLC/azami/actions/runs/49377608522/job/151967175591
[timeout-green-1]: https://github.com/Miraius-LLC/azami/actions/runs/49425473535/job/152136592776
[timeout-green-2]: https://github.com/Miraius-LLC/azami/actions/runs/49423204086/job/152128723119
[timeout-green-3]: https://github.com/Miraius-LLC/azami/actions/runs/49376196939/job/151962116860

In the incident, two normal nextest cases failed. The workspace step
ended at 20:04:02 UTC with exit 1. Docker began force-removal at
20:04:16.540 UTC, with about 126 s left against the nominal deadline of
20:06:22 UTC. The container ID returned at 20:06:48.477 UTC, followed by
network removal in about 0.057 s. The job displayed cancellation at
20:06:50 UTC. Its check annotations independently identify the 15-minute
execution limit and the workspace exit 1. The annotation does not
timestamp the instant that cancellation was requested. The green jobs
finished with 10:05–10:29 of headroom in this cohort.

Other stages also ran slowly in the incident. The failed job and the
`ad501e9` green job restored the same fallback key and archive size
(1,055,217,742 bytes), with markedly different post-download intervals.
The normal nextest build marker was about 259 s in the failure and
57.71–64 s in the successful runs. Those observations support looking
for a runner-wide delay. They leave the cause of the slow Docker command
unresolved because the logs contain no daemon or host I/O timings.

### Decision on the 15-minute limit

Keep the 15-minute limit and leave the workflow unchanged. The
[runner's cleanup implementation at 2.338.2](https://github.com/actions/runner/blob/v2.338.2/src/Runner.Worker/ContainerOperationProvider.cs)
collects service logs, removes the service container, and removes its
network. Its
[Docker command implementation](https://github.com/actions/runner/blob/v2.338.2/src/Runner.Worker/Container/DockerCommandManager.cs)
uses `docker rm --force`, which
[uses SIGKILL for a running container](https://docs.docker.com/reference/cli/docker/container/rm/).
The fast-shutdown line in the cleanup log is timestamped 19:51:33 UTC
inside PostgreSQL's log, during image initialization. The slow interval
is the Docker removal call. Changing PostgreSQL's graceful stop timeout
cannot bound that call. An explicit `docker stop` or `pg_ctl stop` step
would add another wait while the runner would still own removal. Its
effect on total cleanup time remains unmeasured.

If force-removal recurs, retain its daemon and host I/O timings if
available, and compare them with archive extraction and test build
markers. Test an explicit shutdown only if that trace points to
container process exit as the slow part. Preserve the original workspace
exit status and the PostgreSQL fixture checks when comparing candidates.
The observed incident establishes a risk near the job limit, while
the three green jobs support retaining it for the observed workload.
No replacement workflow, CI rerun, or local workspace check was run.

### Follow-up evidence

[Sanitized job metadata and log markers](ci-job-timeout-2026-12-15.jsonl),
SHA-256 `074c5b50cc68777bbbc1ded18d433b1d99aa7dd87b97049b59175fde5efc7f58`.
The four rows retain ordered steps, selected log lines, original-file
hashes and Rust job IDs. The incident row includes the time-limit and
test-exit annotations. Retrieve the source with
`gh run view RUN --json attempt,headSha,createdAt,updatedAt,event,status,conclusion,url,jobs`,
`gh run view RUN --job JOB --log`, and
`gh api repos/{owner}/{repo}/check-runs/JOB/annotations` for the incident.
Original full logs remain available subject to GitHub retention.
