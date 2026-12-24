+++
date = "2026-12-24"
topic = "worker"
trial_kind = "cpu"
title = "Measure Worker CPU while an approved terminal is absent"
status = "Adopted"
reason = "Keep the approved endpoint attached and reuse the existing bounded observation retry."
+++

# Worker CPU while an approved terminal is absent

## Preregistration

Compare an enrolled Worker without a terminal adapter to the same Worker
with an approved explicit endpoint whose socket is absent. The first case
models the effective child configuration on baseline `b80655942` after
managed startup discarded the saved endpoint. The second models the
candidate's retained endpoint. Use the same debug binary and a fresh
loopback SQLite Server and private local state per sample. Use default
Worker timing. Confirm that the Server received the first empty observation
snapshot. Warm each Worker for five seconds, then sample its accumulated
user plus system CPU time across a 20-second wall-time interval. Alternate
the cases twice to show repeat variation. Require the Worker to remain
connected, the socket to stay absent, and the candidate to consume less
than 1% of one logical core during each sample. Measure the Worker process
that runs observation. The managed parent and Server are outside the
sampling boundary.

## Conditions

The production source was at candidate `858f7d7c`. Both cohorts used the
same debug binary with SHA-256
`61145e916f564e3be30b4c6bcb05ec380ba6025aef1fe341ce5cb0d87300291b`.
The source tree was dirty only for benchmark instrumentation in
`apps/azami/tests/shared_entry_compat.rs`. Run the
`enrolled_worker_starts_without_herdr_and_publishes_no_seats` fixture with
its trace proxy enabled, and wait for the proxy's first observation
reply before sampling. In the retained case, register and enable the
bundled plugin in the fixture configuration and pass the absent socket as
the Worker endpoint. Use `sysinfo::Process::accumulated_cpu_time` in
milliseconds for the foreground Worker's PID.

The run used macOS 27.3 arm64 on an Apple M5 Pro with 18 logical CPUs and
Rust 1.100.1. Four scenarios ran sequentially in one shared check slot
with other activity present. One-minute load averages before the
four samples were 8.59, 9.08, 7.27, and 5.36, and 3.97 at the end.

## Results

| Effective Worker configuration | Samples | User plus system CPU | Wall time per sample | Share of one logical core |
| --- | ---: | --- | --- | --- |
| Terminal adapter disabled | 2 | 13 ms, 23 ms | 20.003 s, 20.002 s | 0.065–0.115% |
| Approved endpoint retained, socket absent | 2 | 22 ms, 33 ms | 20.003 s, 20.002 s | 0.110–0.165% |

All four samples completed with exit 0. The Worker stayed alive, and
the endpoint remained absent. The within-cohort spreads were 10 ms and
11 ms. The paired differences were 9 ms and 10 ms. The small sample and
background activity limit the precision of that difference. Absolute CPU
usage depends on the machine and workload.

Raw counters are in [late-terminal-adapter-cpu.csv](late-terminal-adapter-cpu.csv),
SHA-256 `305dc1c74aa75279cbdc1fdea61a153bda0d3cc38c372eb5c845a44b792d53d5`.

## Decision

Keep the approved endpoint attached at startup in
[worker_service.rs](../../../apps/azami/src/worker_service.rs#L600).
The existing observation retry uses exponential backoff from 100 ms to
2 s by default. The highest observed share was 0.165% of one logical
core, below the 1% threshold. The managed-start regression checks that
an approved endpoint is kept even while it cannot answer. The separate
`worker_started_before_herdr_can_seat_and_deliver` integration test uses
a loopback Server and the Worker binary to verify seating, a seated Task
list, and native Message delivery after the socket opens.

## Revisit conditions

Repeat the same two cohorts if the retry cadence or the host discovery
work changes. Reevaluate if this fixture exceeds 1% of one logical core.
