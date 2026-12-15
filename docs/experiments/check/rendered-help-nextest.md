+++
date = "2026-12-15"
topic = "check"
trial_kind = "wall"
title = "Reuse the nextest CLI for rendered help"
status = "In progress"
reason = "Verify the existing help guard with no separate CLI build and compare a matched focused workload."
revisit_when = "Use paired warm-cache wall time for the focused command-surface workload and confirm equivalent help coverage."
+++

# Reuse the nextest CLI for rendered help

## Preregistration

Determine whether moving the rendered help guard into the workspace nextest
suite removes the separate Cargo build while retaining the guard. The primary
metric is elapsed wall time of the focused complete command-surface guard.
The targets are the baseline `xtask/src/command_surface.rs:472` and candidate
`apps/azami/tests/rendered_help.rs` with the standalone entry in
`xtask/src/main.rs`. The standalone command now schedules a focused nextest
run. In the workspace check, the same test runs inside the existing nextest
invocation. This measurement cannot establish a cold CI or full-suite saving.

Use baseline `5cd27629e3669e040f6098dcbb61257235250c54` and the candidate
implementation commit. Use the same ARM64 development Mac, Rust 1.100.1,
nextest 0.9.154, default Cargo dev/test profiles and job settings. Use
separate private warmed Cargo targets, inherited build tools, and no
workspace check or PostgreSQL service. Record candidate and baseline
executable SHA-256 before timing. Record load and competing activity at
the observed boundary. Avoid initiating other builds during sampling.

In each checkout the workload is
`mise exec -- cargo xtask check-command-surface`. The checkout and built
CLI are the fixture. Help uses an empty temporary working/configuration
directory and cleared process environment. Both revisions must collect zero
obsolete forms. The candidate must visit every old command route, verify
both help flags and languages, and still execute the standalone setup help.
Extra visible help topics are allowed if documented. Compare exit status,
finding count and help coverage. Ignore paths, compiler chatter and nextest
formatting when comparing outcomes.

Warm each arm to one successful exit. Then sample A/A once (A, A), followed
by one pair (A, B), serially. Capture stdout/stderr, exit and POSIX time
reported to hundredths of a second. The warm-ups are not samples. Stop
after 15 minutes of preparation or on an unexplained failure or mismatch.
Record every attempted sample and its failure. Do not substitute a sample.
A performance effect is established only if the paired candidate is faster
by more than both 0.25 s and the A/A absolute spread. One pair is descriptive
for this host. Adopt the structural change if coverage holds and the
workspace check no longer schedules a separate Cargo CLI build. Record a
warm-wall effect within the threshold as inconclusive.

## Conditions

Pending.
