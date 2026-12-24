+++
date = "2026-12-24"
topic = "check"
trial_kind = "wall"
title = "Schedule independent E2E scenes concurrently"
status = "On hold"
reason = "The measurement requires an idle machine and a clean checkout of the fixed workload."
revisit_when = "Run the quick stage at jobs 1, 2, 4, 8, and 16 with equivalent scene results under the conditions below."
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
- Start on an idle Apple Silicon macOS machine with one-minute load at
  most 3 and retain OS, CPU, logical cores, RAM, and tool versions.
  Record any preexisting load or prerequisites missing at discovery.
  Count the exact same failed and unexecuted scenes using the scene,
  host suite, and reason. A faster run with new failures or failures
  disappearing does not justify a higher default. Change the default only
  when the gain exceeds the observed one-job spread with equivalent
  results. Treat a changed failure set as a separate observation.

## Conditions

The runner starts one process per scene attempt. Each World creates a
temporary HOME, XDG state, and Ledger. API and health addresses both use
loopback ports selected with port zero. The sockets are released before the
Server binds, so the trial records any bind failures. The plugin's socket
is inside that World's host root. PostgreSQL, when selected outside this
SQLite comparison, uses a World-specific data directory and Unix socket.

## Results

Measurement pending. No performance values are available.

## Decision

On hold. Keep the existing one-job default until the preregistered
comparison is complete. Results may depend on the machine.

## Revisit conditions

Repeat at the same entry point with the same scene set, executable, and
tools on an idle host. Compare the normalized scene results before
choosing a default.
