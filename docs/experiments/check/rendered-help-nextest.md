+++
date = "2026-12-15"
topic = "check"
trial_kind = "wall"
title = "Reuse the nextest CLI for rendered help"
status = "Adopted"
result = "48 existing routes retained and 194 to 214 invocations. Warm standalone A/B was 3.68 s to 4.48 s with 0.07 s A/A spread."
reason = "The workspace check uses its existing nextest run for rendered help and drops the separate Cargo build. The warm standalone comparison did not show a speedup."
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
shipping revision (staged source tree
`90ec2012bc96956e73c039209d2c44d57aa14ebe` before experiment-only edits). Use the same ARM64 development Mac, Rust
1.100.1, nextest 0.9.154, default Cargo dev/test profiles and job settings. Use
separate private warmed Cargo targets, inherited build tools, and no
workspace check or PostgreSQL service. Set `CARGO_INCREMENTAL=0` in both
arms before warm-up and use the existing sccache 0.21.0 setup. Use one
shared queue admission for the whole trial and exclude queue wait from the
timed commands. Record candidate and baseline executable SHA-256 before
timing. Record load and competing activity at the observed boundary. Avoid initiating other builds during sampling.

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

The trial ran on the 18-logical-CPU ARM64 development Mac on macOS 27.3 with
the registered toolchain. VM status and CPU frequency were not measured.
The commands ran serially under one shared queue admission. Its wait was
1,280 s, outside the comparison. The host had other compiler activity.
One-minute load was 22.19 before sampling and 22.20 after. There were one
and seven live Rust compiler processes at those boundaries, respectively.
The change in background activity limits attribution of the wall times.

The artifact SHA-256 values were unchanged across sampling.

| Arm | azami executable SHA-256 |
| --- | --- |
| A | `a4a57f0795bae9d35b773c074eaa66eb92717f43f9d6595b5d9ca34a253b09ce` |
| B | `fac472fc1e2a76ebb35da8e518dd57cffe23c044673eb433ad3fe8694956c652` |

## Results

Both warm-ups succeeded. A took 47.46 s and B took 45.74 s. These runs
prepared the artifacts and are excluded from the paired result. One A/A and
one A/B pair were attempted and completed with exit 0 and zero obsolete
form findings. No samples were excluded.

| Warm pair | First, s | Second, s | Difference, s |
| --- | ---: | ---: | ---: |
| A/A | 3.33 | 3.40 | +0.07 |
| A/B | 3.68 | 4.48 | +0.80 |

The candidate test executed 214 real invocations. The old matrix contains
194 on macOS (48 canonical paths times two flags times two languages plus
setup help in both languages). The paths enumerated from clap matched all
48 in the old matrix, including the hidden recovery verb documented in
setup help. There were no omitted or additional canonical paths. The extra
20 invocations are bare help and nine other public help topics in both
languages. Both versions ran the standalone setup help. The ten focused
xtask matcher and scope tests passed, including rejection of obsolete
forms. No workspace check or Linux test run was made.

The [sample journal](rendered-help-nextest-samples.tsv) records the timings
and SHA-256 of each original combined output. Its SHA-256 is
`44f7978f2686162649b03f886033918f8c5eb57170eceaf15e1b3d82d3b74d92`.
The original logs include local build paths and are retained outside Git.
Contact the project maintainers with the sample log hash for access. The
focused matcher log SHA-256 is
`dc3e69791b6b44dbbce486d2fe1519c96c107b78758dd141157f45cba210a9a4`.
Help used a temporary configuration directory that the test removed when
it exited. The shared slot was released. The private build targets and
original logs were retained for verification.

## Decision

Adopt the structural change. The workspace check calls the source guard and
its existing nextest suite, which supplies the azami executable to the new
test. The former separate Cargo CLI build and 26 lines of hand-maintained
route enumeration are gone. Standalone `check-command-surface` continues
to run both guards and now invokes focused nextest. It was 0.80 s slower in
the warm pair under the observed load. The trial found no standalone
speedup. The candidate rendered-help test itself took 2.13 s in that sample
and covered 20 extra invocations.

The earlier [CI baseline](ci-stage-baseline-2026-12-15.md) attributed 83.621 s
to the then-separate help build within an 86.594 s guard. The current trial
does not establish the resulting CI or full-check elapsed-time change. The
removal of the separate build is structural. The measured wall times depend
on the host, cache state, and concurrent activity.

## Revisit conditions

Measure a matched full-check or CI pair if the release needs a quantified
elapsed-time improvement. Keep the cache state and runner class fixed, and
account for the new test within nextest. Compare against A/A variation before
attributing a speedup.
