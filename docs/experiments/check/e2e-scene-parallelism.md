+++
date = "2026-12-24"
topic = "check"
trial_kind = "wall"
title = "Schedule independent E2E scenes concurrently"
status = "Stopped"
reason = "The shared host was released after one cold run whose product revision predates the ordinary-terminal fix."
revisit_when = "Supply the approved current product executable, then establish a fresh warm baseline and repeat the quick stage at jobs 1, 2, 4, 8, and 16."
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

Use `--azami` with the approved product at `60ef504dc` or its approved
successor. Establish a new baseline with that exact executable for all
job counts. The pending warm order is 1, 2, 4, 8, 16, and 1. Apply the
same 10% start threshold and compare normalized scene results before
choosing a default.
