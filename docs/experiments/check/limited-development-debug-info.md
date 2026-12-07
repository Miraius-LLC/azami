# Limited development debug information

## Question and criterion

Reduce compiler and linker work by setting `[profile.dev] debug = 1`.
Keep the tests, optimization level, and release profiles fixed. Adopt
the setting if both comparison pairs save more user-space retired
instructions than the A/A bound and neither regresses in active wall
time by more than the A/A wall bound.

## Conditions

Measured source: `3523ff810691f440b15ca69623ddcdb660dc94c2`.
Cargo.lock SHA-256:
`83da44125b5d13447a79593fb1cef4f2ae9af9eec0639c47d3c0909b92cfb55f`.
The workload was `cargo nextest run --workspace --locked --profile ci`,
including test compilation. A used the manifest defaults. B used
`CARGO_PROFILE_DEV_DEBUG=1` in the experiment to isolate the manifest
setting. Both used fresh Cargo targets, pre-fetched dependencies in
offline mode, disabled incremental compilation and no compiler wrapper.
The workspace and test inputs were identical.

The x86-64 Linux 7.3.6 host had an AMD Ryzen 9 9955HX and 32 logical
CPUs. The experiment used CPUs 0–7, eight Cargo jobs and eight nextest
workers, Rust 1.100.1, and nextest 0.9.152. Admissions were serialized.
One-minute load at admission ranged from 48.84 to 118.40 for A/A and
29.14 to 51.99 for A/B. Active wall time excludes queue admission.
Instructions were measured with `perf stat -e instructions:u`.

## Results

All eight runs passed the same 60 workspace tests, with one case
skipped by the existing CI profile. The separate PostgreSQL command
was outside the timed workload.

| Trial | Instructions | Active wall (s) | Queue (s) |
| --- | ---: | ---: | ---: |
| A/A 1a | 831,112,681,439 | 152 | 544 |
| A/A 1b | 831,092,090,293 | 173 | 1,136 |
| A/A 2a | 831,116,844,006 | 216 | 1,485 |
| A/A 2b | 831,079,605,434 | 179 | 0 |
| AB: A | 831,008,332,797 | 96 | 0 |
| AB: B | 752,033,144,501 | 81 | 518 |
| BA: B | 752,056,327,621 | 75 | 0 |
| BA: A | 831,021,934,191 | 73 | 0 |

The absolute A/A pair difference peaked at 0.00448% for instructions
and 17.13% for active wall. The fixed bounds were 0.1% and 17.13%,
using the larger of the measured variation and the preselected
floors of 0.1% and 10%. Relative to its paired A, B used 9.5035% and
9.5022% fewer instructions. Active wall changed by −15.63% and +2.74%.
The two instruction reductions cleared the bound and the slower
wall result remained within the wall bound.

## Decision

Adopt `debug = 1` for the development profile. It retains limited debug
information and reduces the detail available for inspecting types and
variables. Release profiles keep
their existing configuration. These results quantify a local cold
compilation workload. The elapsed-time reduction on hosted runners
remains unmeasured.
