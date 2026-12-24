+++
[[trials]]
date = "2026-12-24"
topic = "check"
trial_kind = "wall"
title = "Schedule independent E2E scenes concurrently"
status = "Stopped"
reason = "The shared host was released after one cold run whose product revision predates the ordinary-terminal fix."
revisit_when = "Supply the approved current product executable, then establish a fresh warm baseline and repeat the quick stage at jobs 1, 2, 4, 8, and 16."
anchor = "results"

[[trials]]
date = "2026-12-25"
topic = "check"
trial_kind = "wall"
title = "Compare warm E2E job counts on Linux"
status = "On hold"
reason = "The two one-job runs had different failed scenes. The observed wall-time reduction includes scenes which ended early."
revisit_when = "Use the same product and harness with a stable one-job failure set."
anchor = "linux-warm-sweep"

[[trials]]
date = "2026-12-25"
topic = "check"
trial_kind = "wall"
title = "Compare warm E2E job counts on macOS"
status = "On hold"
reason = "The repeated one-job sample gained one failed scene. Two and four jobs shortened wall time while changing which scenes failed."
revisit_when = "Repeat the mixed workload with stable scene outcomes before considering a different default."
anchor = "macos-warm-sweep"
+++

# Schedule independent E2E scenes concurrently

## Preregistration

- Entry point: `cargo xtask e2e --stage quick --jobs N`. Measure scene
  execution wall time and retain total wall time, scene results, exit
  codes, and the starting resource conditions for each run.
- Baseline: one job. Candidate: jobs 2, 4, 8, and 16. The runner and
  product sources are pinned to
  `e1dc143ffdfeda752f1699e660619557b09d8320` for every trial. Use one
  clean checkout, a single debug build, SQLite, substitute agents, the
  same mixed Team, default Members, and one pass through each scene.
- Sample order: 1, 1, 2, 4, 8, 16. The first run starts from the clean
  checkout and warms the build. Compare the two one-job runs for ordinary
  scene-time variation. Build time is outside the primary timer and
  remains visible in the total. Each higher setting gets one descriptive
  observation. Preserve every exit status.
- Start the sweep when the one-minute load is at most 10% of the logical
  CPU count. The selected host is Linux with 32 logical CPUs. Retain OS,
  CPU, logical cores, RAM, and tool versions.
  Record any preexisting load or prerequisites missing at discovery.
  Count the exact same failed and unexecuted scenes using the scene,
  host suite, and reason. A faster run with new failures or failures
  disappearing does not justify a higher default. Change the default only
  when the gain exceeds the observed one-job spread with equivalent
  results. Treat a changed failure set as a separate observation.

Timing correction recorded during the cold setup: the pinned runner starts
its `Scenes` timer before building the Azami executable. Keep sample 1a
as a cold-checkout observation and exclude it from the warm A/A spread.
Use total wall time as the primary warm metric and take one more
one-job sample after the sweep. The two warm one-job samples bracket
the higher settings. All use the same cached build and command.

## Conditions

The runner starts one process per scene attempt. Each World creates a
temporary HOME, XDG state, and Ledger. API and health addresses both use
loopback ports selected with port zero. The sockets are released before the
Server binds, so the trial records any bind failures. The plugin's socket
is inside that World's host root. PostgreSQL, when selected outside this
SQLite comparison, uses a World-specific data directory and Unix socket.

## Results

CachyOS, Linux 7.3.6-3-cachyos, x86-64, AMD Ryzen 9 9955HX, 32 logical
CPUs, and 54.35 GiB RAM. Initial one-minute load was 0.80. The registered
tools were Claude Code 2.1.358, Codex CLI 0.180.0, Herdr 0.9.5, and
PostgreSQL 19.0. The quick stage used SQLite and substitutes.

| Sample | Jobs | Passed / failed / unexecuted | Reported scene time | Total | Exit |
| --- | ---: | --- | ---: | ---: | ---: |
| Cold checkout | 1 | 6 / 25 / 0 | 360.286 s | 384.285 s | 1 |

All 16 ordinary-terminal scenes failed. The nine failed host-plugin
scenes were `member/add`, `member/delete`, `message/list`,
`message/read`, `message/write`, `server/restart`, `task/close`,
`task/create`, and `team/create`. The product built from the checkout
predates the ordinary-terminal seating fix `787464065`. Its results
were excluded from the concurrency baseline.

The initial clean-checkout command stopped at mise's trust check before
any scenes ran. The configuration was reviewed and trusted for the cold
run. The shared host was released at the end of that run, with no
warm sample or higher job count started. Authorized reviewers can obtain
the original logs from the project coordinator. SHA-256 of the cold
run's `jobs-1a.log` is
`124f362c6e7220bd5a1466289c36efea8f9367c3e45abf34d0f0e3dbcad29e28`.
SHA-256 of the stopped setup attempt's `untrusted-checkout.log` is
`f969da09d633fab414ad074158259d05930825da6e98f19a4073d294e7681ed1`.

## Decision

Stopped with no comparable samples. Keep the one-job default. Machine
dependence and A/A variation are unmeasured.

## Revisit conditions

Pin the harness to `b395efcc551ca77285241e7855dcbda51d603a47`
and the product to `801970acda5fa382c58713b6538ffdac1540fbf1` on each
platform. Use jobs 1, 2, 4, and 1 on 10 logical CPUs for a descriptive
macOS sweep. Use jobs 1, 2, 4, 8, 16, and 1 on 32 logical CPUs for Linux.
The coordinator released a bounded Linux slot on December 25. Estimate the
remaining duration from the first one-job sample and its longest scene.
Use jobs 1, 4, 16, and 1 if the full sequence is projected to exceed the
slot. Record omitted and interrupted samples. Pass the fixed release executable with
`--azami` and explicitly select `--stage quick --agents claude,codex`.
Build the harness before timing. For Linux, wait for explicit release of
both workloads sharing the machine and a one-minute load at most 10% of
logical CPUs. For the macOS sweep, leave normal interactive applications
running and use the approved one-minute load target of at most 6. Record
load immediately before and after each run. Use the two one-job samples
to show variation on macOS and keep Linux times separate.

## Linux warm sweep

CachyOS, Linux 7.3.6-3-cachyos, x86-64, AMD Ryzen 9 9955HX, 32 logical
CPUs, and 54.59 GiB RAM. The one-minute load after compilation was 1.03.
Claude Code 2.1.358, Codex CLI 0.180.0, Herdr 0.9.5, and PostgreSQL
19.0 were installed. Every timed run used SQLite and substitutes, with a
Claude coordinator and Codex Members, and the scene's default number of
Members. Each run planned the same 39 scenes. The runner and host plugin
were built before any timed run. The fixed release executable reported a
clean source tree and commit `801970acda5fa382c58713b6538ffdac1540fbf1`.
Its SHA-256 was
`e40af8677f6680caabe2b8110cb042c164807679392d840abe882d22943ba2c5`.

Wall and process CPU times were measured after acquiring the shared test
slot. Host CPU and I/O pressure are the changes in Linux's `some total`
counters over each run. The counters include host-wide stalls. Scene
signal measurements report median milliseconds, completed waits, and
unresolved waits. Simultaneous waits overlap in wall time.

For each sample, report elapsed seconds, user and system CPU-seconds
from the timed command, admission wait from the shared runner, and
passed, failed, and unexecuted scenes. Report newly failed or recovered
scenes against the first one-job run on that machine. Use paired
begin/end traces to summarize window, conversation input, and Receipt
waits with their missing-end counts. On Linux report host-wide CPU and
I/O pressure deltas separately. Parallel traces overlap, so neither
their sum nor elapsed time minus CPU time is a wall-time breakdown.
Determine the effect against the two one-job samples in the same cohort.
For changes against the earlier macOS baseline, annotate scenes whose
prerequisites, checks, or failure classification changed in the harness
integration. Both the harness and product changed between those cohorts.

All six samples completed before the end of the reserved slot. Each used
one execution per scene and exited 1. The service and its descendants
were gone when the slot was returned. The first-sample scheduling estimate
was corrected from the raw longest scene (67.821 s). The corrected
estimate was 1,360 s with 1,814 s left. The full planned sequence fit.

The wall times below give a rough speed estimate. Many ordinary-terminal
scenes stopped at their first window-list request with exit 15. In the
first one-job sample, several such requests failed about 80 ms after the
scene began. Those scenes still spent time on fixture setup and teardown.

| Sample | Jobs | Wall s | User / system CPU s | Slot wait s | Host CPU / I/O pressure s | Passed / failed / unexecuted | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1a | 1 | 427.84 | 27.04 / 21.62 | 0 | 0.213 / 4.938 | 18 / 21 / 0 | 1 |
| 2 | 2 | 226.68 | 31.93 / 24.10 | 0 | 0.192 / 4.192 | 17 / 22 / 0 | 1 |
| 4 | 4 | 104.26 | 26.34 / 20.64 | 0 | 0.125 / 2.696 | 17 / 22 / 0 | 1 |
| 8 | 8 | 87.91 | 31.31 / 23.82 | 0 | 0.140 / 2.235 | 18 / 21 / 0 | 1 |
| 16 | 16 | 73.07 | 39.46 / 30.28 | 0 | 0.176 / 1.384 | 23 / 16 / 0 | 1 |
| 1b | 1 | 387.01 | 26.83 / 21.18 | 0 | 0.208 / 4.320 | 15 / 24 / 0 | 1 |

| Sample | Window publication | Conversation input | Receipt |
| --- | ---: | ---: | ---: |
| 1a | 20.0/155/25 | 14.0/361/3 | 15.0/238/1 |
| 2 | 20.0/177/24 | 14.5/392/3 | 15.0/259/1 |
| 4 | 20.0/147/29 | 18.0/307/2 | 16.0/203/0 |
| 8 | 22.0/169/20 | 15.0/378/5 | 16.0/248/0 |
| 16 | 26.0/175/22 | 20.0/401/3 | 19.0/264/0 |
| 1b | 20.0/137/31 | 17.5/308/1 | 15.0/207/0 |

| Sample | Newly failed compared with 1a | No longer failed compared with 1a |
| --- | --- | --- |
| 2 | `message/write` (ordinary terminals), `pane/list` (ordinary terminals), `task/list` (ordinary terminals), `task/wait` (ordinary terminals) | `task/cancel` (ordinary terminals), `task/read` (ordinary terminals), `worker/start` (ordinary terminals) |
| 4 | `message/write` (ordinary terminals), `task/list` (ordinary terminals), `task/wait` (ordinary terminals) | `task/read` (ordinary terminals), `worker/start` (ordinary terminals) |
| 8 | `task/create` (herdr), `worker/restart` (herdr), `message/write` (ordinary terminals), `task/wait` (ordinary terminals) | `message/list` (ordinary terminals), `message/read` (ordinary terminals), `task/read` (ordinary terminals), `task/write` (ordinary terminals) |
| 16 | `task/list` (ordinary terminals) | `message/list` (ordinary terminals), `task/cancel` (ordinary terminals), `task/read` (ordinary terminals), `task/write` (ordinary terminals), `worker/restart` (ordinary terminals), `worker/start` (ordinary terminals) |
| 1b | `message/write` (ordinary terminals), `task/list` (ordinary terminals), `task/wait` (ordinary terminals) | — |

- Herdr: `member/delete`, `member/move`, `member/show`, `server/restart`, `worker/start`.
- ordinary terminals: `member/add`, `member/delete`, `member/move`, `member/show`, `message/list`, `message/read`, `server/restart`, `task/cancel`, `task/close`, `task/create`, `task/read`, `task/write`, `team/close`, `team/create`, `worker/restart`, `worker/start`.

### Time by host suite

Summed scene durations include overlapping runs. Passed-scene sums use
all successes of each sample. The same-scene column uses only the scenes
that passed in all six samples, keeping the comparison set fixed.

| Sample | Suite | Planned | All scenes s | Passed | Passed scenes s | Same scenes | Same passed scenes s |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1a | ordinary terminals | 20 | 244.487 | 4 | 25.688 | 0 | — |
| 1a | Herdr | 19 | 182.973 | 14 | 115.870 | 12 | 93.441 |
| 2 | ordinary terminals | 20 | 261.399 | 3 | 19.129 | 0 | — |
| 2 | Herdr | 19 | 188.423 | 14 | 115.796 | 12 | 93.312 |
| 4 | ordinary terminals | 20 | 220.942 | 3 | 18.600 | 0 | — |
| 4 | Herdr | 19 | 179.196 | 14 | 118.202 | 12 | 94.966 |
| 8 | ordinary terminals | 20 | 283.643 | 6 | 38.828 | 0 | — |
| 8 | Herdr | 19 | 186.283 | 12 | 95.459 | 12 | 95.459 |
| 16 | ordinary terminals | 20 | 269.423 | 9 | 70.763 | 0 | — |
| 16 | Herdr | 19 | 201.791 | 14 | 128.887 | 12 | 103.871 |
| 1b | ordinary terminals | 20 | 200.003 | 1 | 5.782 | 0 | — |
| 1b | Herdr | 19 | 186.638 | 14 | 115.795 | 12 | 93.310 |

Twelve Herdr scenes passed in every sample. Their summed time ranged
from 93.310 to 103.871 s. No ordinary-terminal scene passed in every
sample. Total wall time changed from 427.84 to 387.01 s across the two
one-job samples, and the closing sample added three failures. Scenes
with different outcomes also changed which work ran through completion.

Keep the one-job default. The observed 5.85× wall-time difference at
16 jobs includes this changing workload. Revisit a higher default on a
baseline with stable outcomes and a fixed set of successful scenes.
The same harness pins the first window-list result, task receipt, and
end-of-delivery assertions across these Linux runs. The historical
baseline used a different executable and test harness.

SHA-256 of the original run logs is retained here. The logs are available
from the project coordinator.

| Log | SHA-256 |
| --- | --- |
| `jobs-16.log` | `8f6dab81583a73f8bc9dff64891a393bc0bd3f1c0d3052cf8aab8c7dfa42e888` |
| `jobs-1a.log` | `62ac5840307eb32a0dc137400ac22a557094efe316803c11ac0afe2f83e3887f` |
| `jobs-1b.log` | `d0817aa50c8dde954d1598e81de950f582719fcca9d87c42f6f419bdd2b5cc58` |
| `jobs-2.log` | `21111a7e84429549b7efdcc042789c8e6ffa9cc53d506c4cffb4e0f2c08380b4` |
| `jobs-4.log` | `6186421e9724b6475462d4fbcdbd7c715180d46f21643f3c9efc36bab8c9f474` |
| `jobs-8.log` | `cd1833fba20ec075f0410099c8f3351d79414a51e962cd48f2d69265ffd26af6` |

## macOS warm sweep

macOS 27.3, Darwin 27.3.0 arm64, Apple M1 Max, 10 logical CPUs, and
64 GiB RAM. The runner and clean release executable were pinned to the same
revisions as the Linux sweep. A fresh checkout built the runner and the
host-plugin example before timing. The installed tools were Claude Code
2.1.358, Codex CLI 0.180.0, Herdr 0.9.5, and PostgreSQL 19.0. The
measured runs used SQLite. The macOS executable SHA-256 was
`5a4b409cd64deaaa39406f4ad7ba506a6d1fccc51d0656416009f827a22bd330`.

The coordinator approved an initial one-minute load of up to 6 with the
usual interactive applications present. The measurement started at 5.09.
The four mixed runs used a Claude coordinator and Codex Members. The
Claude-only run supplies one role comparison and sits outside the four
mixed runs. The first and last one-job mixed runs show within-machine
variation. Compare only the macOS samples with each other. Linux and
macOS wall times describe different machines and workloads.

| Sample | Jobs | One-minute load before → after | Wall s | User / system CPU s | Passed / failed / unexecuted | Exit |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1a | 1 | 5.09 → 5.62 | 605.59 | 49.71 / 43.23 | 30 / 9 / 0 | 1 |
| 2 | 2 | 5.62 → 6.30 | 302.53 | 48.05 / 41.36 | 29 / 10 / 0 | 1 |
| 4 | 4 | 6.30 → 4.02 | 164.60 | 46.93 / 41.10 | 28 / 11 / 0 | 1 |
| 1b | 1 | 4.02 → 4.11 | 597.03 | 50.77 / 42.97 | 29 / 10 / 0 | 1 |

The closing one-job run was 8.56 s shorter than the opening run and added
Herdr `task/wait` to the failure set. Two jobs were about 2.00× faster and
four jobs were about 3.68× faster than the first one-job run. These
ratios give a rough speed estimate and include early exits.

| Jobs | Newly failed compared with the first run | No longer failed |
| ---: | --- | --- |
| 2 | Herdr `member/add`, Herdr `task/read` | Ordinary-terminal `member/add` |
| 4 | Herdr `member/add`, ordinary-terminal `server/restart` | — |
| 1 (repeat) | Herdr `task/wait` | — |

Per-suite scene durations add the time of each scene, including overlapping
runs. Passed scenes reached the end of their assertions. The last two
columns use the fixed set of 15 ordinary-terminal and 11 Herdr scenes
that passed in all four mixed runs.

| Sample | Suite | All scenes s | Passed | Passed scenes s | Common passed scenes s |
| --- | --- | ---: | ---: | ---: | ---: |
| 1a | ordinary terminals | 366.179 | 16 | 185.076 | 131.638 |
| 1a | Herdr | 238.115 | 14 | 145.774 | 121.132 |
| 2 | ordinary terminals | 360.175 | 17 | 193.414 | 129.782 |
| 2 | Herdr | 237.860 | 12 | 137.053 | 128.913 |
| 4 | ordinary terminals | 389.692 | 15 | 133.007 | 133.007 |
| 4 | Herdr | 240.973 | 13 | 145.288 | 128.447 |
| 1b | ordinary terminals | 363.380 | 16 | 181.428 | 128.091 |
| 1b | Herdr | 232.279 | 13 | 138.014 | 122.042 |

Keep the one-job default. The common ordinary-terminal scenes took
128.091–133.007 summed seconds. The common Herdr scenes took
121.132–128.913 summed seconds. One sample at each higher setting and
changed failure sets leave workload-level equivalence unresolved.

After the mixed runs, one Claude-only run took 471.91 s and exited 1
with 27 passed, 10 failed, and two unexecuted. One-minute load moved from
4.11 to 5.56. Both unexecuted cases were agent replacement scenes that
require two distinct agents. The complete macOS sweep included five
runs and left no measurement processes in the shared slot.

| Log | SHA-256 |
| --- | --- |
| `jobs-1a.log` | `0cb1a06d59ba928a2d9649bd9b1afdbc49c0a2859d5aa12e1a77c1769ce4209a` |
| `jobs-1b.log` | `e314cb7af5f1ad9f2848d82de799104fca5b3e0f5c8d068c143719e7d7b765cf` |
| `jobs-2.log` | `268ab3c4a7b98731c7d2523723032b31c39373d754156438ddc3b2569ba53bab` |
| `jobs-4.log` | `cf92009d4fbe5b0188c1b45424e0b7f76a04cace4ccf6dc1a22f4e73f4ed6373` |
| `jobs-claude.log` | `d7303f9b20fc223a5d3b1e5e22e011e1cb7d21e5064828222925f8405845bef8` |
