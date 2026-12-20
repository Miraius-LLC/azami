+++
date = "2026-12-20"
topic = "worker"
trial_kind = "cpu"
title = "Measure native Claude terminal discovery with 30 windows"
status = "Adopted"
reason = "A single-window recheck used 55 microseconds of CPU; 30-window polling stayed below the preregistered threshold."
+++

# CPU cost of native Claude terminal discovery with 30 windows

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
`d9a2e428`. Prefer targeted delivery checks for correctness and bounded
work. Leave the 500 ms interval as it is if two scans per second would
use less than 2% of one CPU core on this fixture. Stop and record failures
if the process count or route identity changes during sampling.

## Conditions

One run on macOS 27.3 arm64 with an Apple M5 Pro and 18 logical CPUs.
The Rust version was 1.100.1 and the dev test profile was warm.
The candidate was `339a0e98`. The test binary SHA-256 was
`0dc5d0975a140117b68c9709468bb5f795688f61732a5323ac4a7fb9224c67a6`. Both the initial and final load averages were
14.71, 14.90 and 17.27. The test used one shared check slot.
Other machine activity remained present. CPU time is for the test
process and excludes the fixture subprocesses, setup and teardown.

All 30 verified foreground registrations were in the same disposable
configuration. The only targeted destination was fixture-0. The fixture
closed all 30 terminal processes and removed its temporary directory.

## Results

| Operation | Completed passes | CPU per pass | Wall time per pass |
| --- | ---: | ---: | ---: |
| Full observation, A1 | 100 | 1.001 ms | 1.022 ms |
| Full observation, A2 | 100 | 0.970 ms | 0.972 ms |
| Known destination | 100 | 0.055 ms | 0.053 ms |

The two scan samples span 0.031 ms CPU per pass. At two scans per second,
the observed scan cost is about 0.20% of one CPU core. A targeted check
uses about 18 times less CPU than the average scan on this fixture.
All samples completed with the same target and 30 valid routes.

The portable output is [ordinary-claude-terminal-discovery-cpu.txt](ordinary-claude-terminal-discovery-cpu.txt),
SHA-256 `7050e301cbbfe0b9a73ccfc14a59b3949810ac19f6db9d087f8e0c777053024b`. The full local tool log had the same
timer output. The committed record removes checkout paths and absolute
times. It preserves the raw CPU and wall-time sample totals.

## Decision

Adopt the targeted recheck for a known destination and retain the 500 ms
observation interval. The 2% preregistered cutoff concerns the polling
loop on these inputs. The absolute CPU cost depends on the machine and
the process and filesystem workload. The measured ratio is descriptive
and does not establish an end-to-end delivery speedup.

## Revisit conditions

Repeat the same 30-PTY fixture if foreground discovery changes, or if
the polling cost reported for a comparable machine exceeds 2% of a core.

## Separate run from the other development line

A second run used candidate `f187032f` (baseline `83651453`) and test
binary SHA-256 `5f2f149ae6b000174c63de6d27a51d1b72cde2165f9b350a722e2d66972bf0c3`.
It used the same macOS version, hardware model, workload and sample counts
described above. Load averages at the start and end were 20.67, 17.77 and
17.63. The 30 disposable terminal processes were cleaned up.

| Operation | Completed passes | CPU per pass | Wall time per pass |
| --- | ---: | ---: | ---: |
| Full observation, A1 | 100 | 0.998 ms | 0.997 ms |
| Full observation, A2 | 100 | 0.969 ms | 0.968 ms |
| Known destination | 100 | 0.053 ms | 0.051 ms |

The A/A CPU spread was 0.029 ms per pass. At two scans per second, the
observed polling cost was about 0.20% of one CPU core on that fixture.
The [separate portable output](ordinary-claude-terminal-discovery-cpu-repeat.txt)
has SHA-256 `126d59c968b4aab29478f0be25eba587ec20f93fe8a8ed27e5643eeaef234412`.
