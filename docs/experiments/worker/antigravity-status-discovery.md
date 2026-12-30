+++
date = "2026-12-31"
topic = "worker"
trial_kind = "io"
title = "Cost of Antigravity status discovery without active windows"
status = "Adopted"
reason = "Missing directories skip the blocking scan, and one sweep removes every ended callback in the fixture."
+++

# Cost of Antigravity status discovery without active windows

## Preregistration

Compare the status-discovery work added to a Unix observation. Vary the
number of ordinary windows (1, 30, and 60) and whether the status
directory is absent or contains that many callback files from reaped
fixture processes. Include a second scan after the cleanup. Fixed input
windows must remain visible and the fixture must not find an active
Antigravity receiver.

The reference `8ddf22caf` has no shared receiver scan. The integrated
`9fe6dae02` starts a blocking job and tries to open the directory even
when it does not exist. The cleanup at `b18f1e3c0` adds early directory
inspection and removes a private, matching callback only after the
owning process generation is proven ended. The follow-up moves the
same directory check ahead of the runtime-catalog lookup and pane
filter. Targets are `apps/worker/src/foreground/antigravity.rs`
(`status_directory`, `scan_receivers`, `qualify_adapter_panes`) and
`packages/plugin/src/unix_process.rs` (`launch_state`).

Use synthetic native window strings, the production process-stamp
and process-exit checks, and the filesystem portions of the old and
new observers. Phase the baseline with two equivalent cohorts on the
same fixture. Alternate the four run positions across five cohorts
of eight single observations each. Time only the discovery and fixed
window fixture loop. Count the metadata test, directory-open calls,
process probes, and status JSON opens separately. Measure peak
resident memory for the entire fixture process with `/usr/bin/time -l`,
including setup. It does not measure resident memory per observation.
Evaluate both latencies and memory against the baseline A/A spread.

Adopt the missing-directory fast path if it uses one directory
metadata test and does not open the directory or start a blocking
job. Confirm that the stale callback files are all collected after
one scan, and that the next scan does no per-callback process or file
work. Do not claim a full Herdr or Worker throughput result from the
isolated discovery fixture.

## Conditions

December 31, 2026. Apple M1 Max, arm64, macOS 27.3 (26C62), Rust
1.101.0, optimized release fixture. The three discovery paths were in
the same binary (SHA-256
`bc7a121f6c1513565d48ef3d3daa5bbd7f04485a6f1270ca7c803b5d58c3fe84`).
The benchmark ran sequentially in one shared check slot. Another slot
could run checks. The one-minute host load ranged from 9.07 to 10.32.
CPU affinity, frequency, and the other slot's exact activity were not
controlled. One cohort is eight measured scans in a new process, each
with a separately generated directory or absent path. All five
cohorts completed. No live provider or real terminal host was used.

## Results

Times are microseconds per scan (p50/p95/p99, 40 samples per cell).
Peak RSS is the median of five whole fixture processes, in KiB. The
RSS columns include the runtime and fixture setup. Tail quantiles are
descriptive for this sample size.

| Windows | Directory | Baseline time | Integrated time | Candidate time | Peak RSS, baseline / integrated / candidate |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | Absent | 0.00/0.08/0.29 | 10.54/47.29/82.75 | 3.21/9.46/24.96 | 1840/1888/1840 |
| 30 | Absent | 0.04/0.08/0.21 | 24.33/80.58/226.83 | 3.17/12.54/93.83 | 1840/1888/1840 |
| 60 | Absent | 0.04/0.13/0.17 | 15.38/60.58/68.04 | 3.00/8.79/8.88 | 1840/1888/1840 |
| 1 | Stale | 0.04/0.13/0.17 | 75.13/129.33/153.96 | 141.75/241.42/267.38 | 1952/2016/2032 |
| 30 | Stale | 0.17/0.21/5.83 | 94.75/141.75/163.08 | 1528.33/2053.04/3572.58 | 2112/2160/2176 |
| 60 | Stale | 0.17/0.25/0.25 | 122.13/174.00/219.88 | 2900.79/3515.75/3801.33 | 2096/2176/2208 |

Both baseline cohorts made zero agy filesystem calls. Their median
time differed by at most 0.05 µs, and their p95 by at most 0.05 µs.
The largest median baseline-to-baseline RSS difference was 32 KiB
with stale-file fixture setup. An absent-directory candidate process
had a baseline median RSS of 1840 KiB in all cohorts, within the
baseline spread.

| Directory and phase | Baseline | Integrated | Candidate |
| --- | --- | --- | --- |
| Absent | No work | One directory-open attempt fails inside one blocking job | One metadata test, no directory open or blocking job |
| Stale, with N files | No work on the N files | One directory open, N process probes, N rows remain | Two directory opens, N process probes, zero rows remain |
| Repeat after cleanup | No work | Same N files and probes | Two directory opens, zero process probes, zero rows remain |

All cohorts opened zero status JSON payloads on the measured paths.
The candidate's second scan after cleanup took 55.13, 65.71, and
64.46 µs at the median for 1, 30, and 60 original files, respectively.
Its RSS is included in the candidate process measurement.

## Decision

Adopt the absent-directory check and stale generation cleanup. The
missing-directory path does one metadata test before parsing the
runtime catalog or considering the pane candidates. Cleanup has a
one-time cost that grows with the number of records removed. The next
scan still enumerates the empty private directory and does no
per-record work. Keep the directory available for concurrent title
callbacks.

The syscall counts establish work removed on the exercised paths. The
elapsed and RSS values depend on the host, the blocking runtime, and
filesystem state. They do not bound full Worker scans or claim unchanged
global memory use across providers.

The per-process timing outputs, raw sample tables, and fixture sources
are retained with the run. They include local execution details. For
access, contact the maintainers with journal checksum
`95f0022fba4a1ae2a654392a78d68f0503149a3bfe7a07ff9fa2ca6dd9a25c8c`.
The aggregate sample table has SHA-256
`2a5fc33cfec26fd728dcba8003663c37891a7455389247f2e6bef513f2a18d2b`.
Every fixture process exited, and generated records were confined to
the isolated measurement directories.

## Revisit conditions

Recheck the same window sizes if the missing-directory path starts
opening the directory or scheduling a blocking scan. If an empty
directory after cleanup adds appreciable observation time in a full
Worker measurement, compare that entry point with matched A/A and
A/B workloads before adding cache state.
