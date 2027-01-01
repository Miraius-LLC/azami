+++
date = "2026-12-30"
topic = "worker"
trial_kind = "latency"
title = "Reuse the macOS process table for foreground verification"
status = "Declined"
reason = "At about 1,400 PIDs, retaining the table raised warm enumeration p95 from 16.07 to 17.65 ms and concurrent p95 from 20.22 to 38.52 ms."
revisit_when = "Reopen after a PID-only enumeration is available through an approved safe API. Compare paired foreground behavior, including a stopped job in a different group on the same TTY."
+++

# macOS process table reads during foreground verification

## Preregistration

Compare the fresh-table behavior from `69b56a470` with a process-local
`Mutex<Option<System>>` prototype using the same locked sysinfo 0.40.5
and `ProcessRefreshKind::nothing()` with `All` and dead process removal.
The prototype will expose an empty PID list when it cannot refresh.
It must preserve live PID membership, remove the test child after it is
reaped, and leave per-PID ownership, generation, TTY and stopped-job
verification intact. The target entry points are
`packages/plugin/src/claude_process.rs:455` and
`apps/worker/src/foreground.rs:14`.

Use one Apple silicon macOS host, its existing process table of about
1,400 PIDs, and a disposable PTY whose foreground process holds a
synthetic rollout file open. Keep that foreground process alive for both
arms. Each arm runs in its own process. The harness uses the unchanged
foreground source with only the PID-list function routed to the selected
arm. It invokes the matching baseline implementation directly for fresh
PID enumeration. No live Worker or Server configuration changes.

Run fresh/fresh and fresh/retained process pairs. For each entry point,
record one first sample in each process, then 30 warm samples per arm,
alternating which arm goes first. For each PID-list arm, also take 10
pairs of simultaneous calls and compare their full invocation times,
including any mutex wait. Record process counts and load at the
boundaries and RSS after the warm samples. RSS includes the loaded
process and its allocator. It is not an allocation inventory.
Require a warm p95 of at most 5 ms for the PID-list change to qualify.
Record the foreground result separately because it still verifies the
current terminal and its jobs. Abort a cohort that loses the foreground
conversation, cannot identify the fixture, or omits the owned child
before exit. Do not substitute the first sample for a warm observation.
The idle Worker CPU effect is outside this microbenchmark.

## Results

Run on 2026-12-30 at 11:22 JST on an Apple silicon Mac with macOS 27.3,
10 logical CPUs, Rust 1.101.0 and an optimized release probe. The unmodified
product base was `69b56a47030334eb99901e1298cd20d591b4d93a`. The fresh
implementation and uncommitted retained prototype ran in separate instances
of the same binary. All four cohorts began and ended at 1,399 host PIDs.
Enumeration returned 1,395 PIDs in both A/B arms. The one-minute load
was 9.81 to 9.35. There was no injected load. CPU affinity and ambient
activity outside the run were unmeasured.

| Series | Entry | Arm | First (ms) | Warm n | Warm p50 / p95 / max (ms) |
| --- | --- | --- | ---: | ---: | --- |
| A/A | PID list | Fresh 1 | 15.58 | 30 | 14.63 / 15.97 / 16.07 |
| A/A | PID list | Fresh 2 | 14.84 | 30 | 14.40 / 16.54 / 16.54 |
| A/A | Foreground proof | Fresh 1 | 16.65 | 30 | 15.96 / 17.27 / 17.33 |
| A/A | Foreground proof | Fresh 2 | 17.07 | 30 | 15.94 / 18.06 / 18.89 |
| A/B | PID list | Fresh | 15.72 | 30 | 14.46 / 16.07 / 16.41 |
| A/B | PID list | Retained | 14.53 | 30 | 16.64 / 17.65 / 19.35 |
| A/B | Foreground proof | Fresh | 16.94 | 30 | 15.54 / 17.09 / 17.35 |
| A/B | Foreground proof | Retained | 16.09 | 30 | 17.72 / 19.49 / 22.32 |

| Two concurrent PID-list calls | Calls per arm | p50 / p95 / max (ms) |
| --- | ---: | --- |
| A/A fresh 1 | 20 | 18.49 / 22.76 / 22.81 |
| A/A fresh 2 | 20 | 19.42 / 22.09 / 22.11 |
| A/B fresh | 20 | 18.98 / 20.22 / 20.38 |
| A/B retained | 20 | 27.20 / 38.52 / 41.48 |

The foreground positive and self/child membership checks passed in every
arm. An exited child disappeared on the first refresh after reaping.
Actual PID reuse and a kernel enumeration failure were unmeasured. In
the prototype, a zero refresh count returned an empty list rather than
exposing old membership. In the upstream implementation, a changed
start time recreates process details, and the full refresh with dead
removal drops entries that were never marked updated. The caller still
checks live generations independently of the list.

After the warm PID-list series, whole-process RSS was 8.64 MiB fresh
and 7.20 MiB retained. The foreground pair was 8.66 and 7.61 MiB.
These snapshots show no RSS increase in this run. They do not quantify
the retained allocation independently of the allocator and process
working set. Waiting on the shared mutex is included in the concurrent
latency. Its duration alone was unmeasured. A simple first-call failure
to compile the probe was followed by a successful build after adding
the already-used process-info package to the probe manifest only.

### Calls per command

Thirty successful `azami member show` calls from a seated Herdr window at
`0928495f2` each made two Worker lookups. The ordinary foreground proof lists
PIDs once per lookup, so removing that cost would save about 30 ms per command
at the measured median. Four of those calls spent 284–319 ms in local work with
the same two lookups. PID listing therefore explains only part of that delay.
The saving is an estimate from the single-call timings.

Correction, 2027-01-01: this estimate does not apply to Claude Code windows.
A [later count](seated-command-process-enumeration.md) found that their two
lookups make no full list. Unmanaged Codex windows still make one per lookup.

## Decision

Decline process-table reuse. Its 17.65 ms warm p95 missed the 5 ms limit.
Sysinfo 0.40.5's Darwin implementation calls `update_process` for every
listed PID. Even its known-PID path calls `get_bsd_info`,
`get_process_infos` using `KERN_PROCARGS2`, and
`proc_pidinfo` for thread data. The public refresh flags can disable
some optional fields, while the raw list function remains private.
The observed latency numbers depend on the host and process mix.

The first caller in each process would still pay for a fresh table.
`plain.rs:270` reaches it during ordinary Claude observation setup,
and `managed_codex.rs:209` reaches it when an existing launch directory
needs ownership reconciliation. A newly created directory returns before
listing PIDs. The two sites in `foreground.rs:174` and `:176` are
exclusive branches of one proof. A shared sweep may cache the list,
while a single proof or a contended sweep reads independently.

The existing `proc_pidinfo` dependency provides per-PID information.
The published `child-tree-macos` release offers a group list, which
cannot cover stopped jobs in a different group on the same terminal.
A future safe list API remains a candidate. The safe `libproc` wrapper
adds bindgen and libclang to the macOS build and does not surface a
filled buffer as an incomplete result. Neither dependency was added.

## Same-TTY feasibility

Darwin's native `proc_listpids(PROC_TTY_ONLY, ...)` accepts the terminal
device number. In a separate, disposable PTY, it returned both the
foreground process and a stopped job deliberately placed in a different
process group. The cold call was 0.441 ms. Across 30 warm calls, the
p50/p95/max were 0.026/0.027/0.030 ms at one-minute load 8.32.
This C diagnostic is not an Azami implementation and only measured the
kernel selection. A future safe wrapper must report incomplete results,
retain fresh checks for the foreground PID and every relevant stopped job,
and leave the full-system callers covered separately.

## Evidence

The [paired timings](macos-pid-enumeration.tsv) have SHA-256
`4e448a668ea06a062a645f29744c04b8f445c6d61cb550aaafaaca482464da82`.
The [TTY probe timings](macos-tty-pid-enumeration.tsv) contain sample
number, PID count and milliseconds. The LF-normalized copy has SHA-256
`6847e3af3af355c23282916397eaa0429274f69478e8e29156f5590af1ea0fe8`.
The original PTY output had SHA-256
`9d10e55f86e12920ee9c14331f4c9db05ab85942f263a42d236c7490a6541170`.
The optimized probe binary SHA-256 was
`524625b53636a217f19bb238ee57670a6401ad5ecb09cf9ea6a67b45357e5c25`.
The original probes and condition logs are retained separately.
