+++
date = "2026-12-20"
topic = "worker"
trial_kind = "cpu"
title = "Measure native Claude terminal discovery with 30 windows"
status = "Adopted"
reason = "A single-window recheck used 53 microseconds of CPU and 30-window polling stayed below the preregistered threshold."
+++

# CPU cost of native Claude terminal discovery with 30 windows

The measured ordinary-terminal discovery implementation is outside develop.

Target: `apps/worker/src/claude/plain.rs:384` in the candidate. The measurements establish CPU cost for this fixture; machine independence is Unverified.

## Preregistration

Use a single disposable macOS run with 30 foreground PTYs. A local process
in each PTY publishes a Claude-format registration and accepts Unix
connections with its own PID. Use synthetic session IDs and no model
requests. The input route is apps/worker/src/claude/plain.rs. Keep the
same 30 live processes, one configuration, one selected destination and
the same build throughout the run. The entry point is
`cargo test --locked -p azami-worker --lib measure_thirty_terminal_routes -- --ignored --nocapture`.

Warm up the full observation once and verify exactly 30 independent routes.
Measure user plus system CPU time for two samples of 100 warm full scans
and one sample of 100 destination checks. Also record wall time. Each
destination check must keep the expected session and window. The two
scan samples give an A/A spread. The targeted check is a comparison of
work units on the same build. It reproduces the full lookup work
direct delivery used before the change. It does not measure a separate old
binary or end-to-end latency. The baseline for the change is
`83651453`. Prefer targeted delivery checks for correctness and bounded
work. Leave the 500 ms interval as it is if two scans per second would
use less than 2% of one CPU core on this fixture. Stop and record failures
if the process count or route identity changes during sampling.

## Conditions

One run on macOS 27.3 arm64 with an Apple M5 Pro and 18 logical CPUs.
The Rust version was 1.100.1 and the dev test profile was warm.
The candidate was `f187032f`. The test binary SHA-256 was
`5f2f149ae6b000174c63de6d27a51d1b72cde2165f9b350a722e2d66972bf0c3`. The initial and final load averages were
20.67, 17.77 and 17.63. The test used one shared check slot with
other machine activity present. CPU time is for the test process and
excludes the fixture subprocesses, setup and teardown.

The fixture verified 30 foreground registrations in one disposable
configuration. The selected destination was fixture-0. The fixture
closed all 30 terminal processes and removed its temporary directory.

## Results

| Operation | Completed passes | CPU per pass | Wall time per pass |
| --- | ---: | ---: | ---: |
| Full observation, A1 | 100 | 0.998 ms | 0.997 ms |
| Full observation, A2 | 100 | 0.969 ms | 0.968 ms |
| Known destination | 100 | 0.053 ms | 0.051 ms |

The two scan samples span 0.029 ms CPU per pass. At two scans per second,
the scan cost is about 0.20% of one CPU core on this fixture. A targeted
check uses about 19 times less CPU than the average full scan. All
samples completed with the expected destination and 30 valid routes.

The portable output is [ordinary-claude-terminal-discovery-cpu.txt](ordinary-claude-terminal-discovery-cpu.txt),
SHA-256 `126d59c968b4aab29478f0be25eba587ec20f93fe8a8ed27e5643eeaef234412`. Its sample totals match the local tool log.
Checkout paths and absolute times are omitted.

## Decision

Adopt targeted rechecks for known destinations and retain the 500 ms
observation interval. The observed load stayed below the preregistered
cutoff of 2% of one core. The absolute cost depends on the host and
filesystem workload. This result measures discovery CPU, with no claim
about end-to-end delivery latency.

## Revisit conditions

Repeat the 30-PTY fixture when foreground discovery changes or when a
comparable installation measures polling above the 2% cutoff.
