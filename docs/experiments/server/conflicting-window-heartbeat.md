+++
[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Reuse Ledger history for conflicting window Heartbeats"
status = "Adopted"
reason = "With one conflicting window, writer hold p95 fell from 238.823 to 4.662 ms and concurrent writer acquisition p95 from 224.139 to 2.861 ms. The change preserves seat and notice checks."
revisit_when = "Compare both writer timings against the zero-window control if the implementation changes or cold-cache behavior becomes material."
anchor = "results"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Compile the concurrent writer fixture"
status = "Stopped"
reason = "The fixture moved two identifiers that were needed for the subsequent probe. Cargo exited 101 before any measurement."
revisit_when = "Retain the Team and Member identifiers and rerun the 30,000-Event fixture in disposable PostgreSQL 19."
anchor = "setup"

[[trials]]
date = "2026-12-30"
topic = "server"
trial_kind = "latency"
title = "Seed the concurrent writer fixture in a long transaction"
status = "Stopped"
reason = "Reader renewal expired during synthetic history setup under host load. The test exited 101 before recording a pair."
revisit_when = "Seed the same Events in batches of 256 and repeat both arms on PostgreSQL 19 without changing the timing probes."
anchor = "setup"
+++

# Conflicting window Heartbeat contention

## Preregistration

A seated window can keep reporting a different conversation without
proof of continuity. The Server checks the same conflicting seat on
successive Heartbeats. Compare the existing full history replay with
reuse of the committed Team history inside the writer transaction.
The entry is WorkerHeartbeat at `apps/server/src/workers.rs:1021`.
The conflicting seat is selected at
`apps/server/src/workers/direct_delivery.rs:335` and the baseline
replay runs at `packages/storage/src/ledger/rebind.rs:298`.

Time the rebind writer from acquisition through the database completion
response. Start a second writer for another Team during each Heartbeat
and time acquisition, including pool checkout and transaction start.
Capture the append through commit as a secondary measure. The candidate
should reduce both p95 values by at least 20 ms for a conflicting window
and exceed the variation of the two zero-window control blocks.
Preserve the original seat and verify rebind and notice behavior.

## Conditions

Use baseline `33264869bbc9d3b27a12adc134d407c785fb0376` and the
candidate on the same disposable PostgreSQL 19 VM. Each arm restores the
same synthetic shape with 29 Teams, 58 seats and four Nodes. The Team
with the conflicting seat has 30,000 generated Events and three seating
and start Events. That Node has 50 observed windows, with zero or one
showing a different conversation. The probe appends an Event on another
Team through the normal Ledger writer, from a separate Storage pool.

Each arm uses 0/1/1/0 order, with 30 measured pairs and one warm-up pair
per block. Start the probe after a nominal 5, 15, or 30 ms. The local
PostgreSQL connection uses a relay with no added delay. Keep both blocks
and inspect their spread separately. The matched arms run in sequence.

The host used an Apple M1 Max with 10 logical CPUs and 64 GiB of memory.
The VM had 2 vCPUs and 2 GiB of RAM. The Rust toolchain was 1.101.0; the
test and Server used the dev profile. The shared runner serialized the
runs. Host activity was uncontrolled, and the zero-window cohort serves
as the control for timing drift. One-minute host load was 16.86 near
the arm transition and 32.29 after prototype timing. The result depends
on host load,
database latency, hardware, and the size and warmth of the Team history.

<a id="setup"></a>

## Setup attempts

The first fixture build consumed two values later needed by the probe
and exited 101. After correcting that, the second attempt exceeded the
reader renewal budget during synthetic history setup under host load,
then exited 101 before a measured pair. The completed run seeds the
same Events in writer transactions of at most 256 Events. Both failed
attempt logs are retained.

<a id="results"></a>

## Results

Each arm contributed 60 measured pairs per condition, 120 per arm.
Four additional warm-up pairs per arm are excluded. The fixture
confirmed all trial writes were committed and both rebind situations
preserved the conflicting Team's original history. Values below are
baseline → prototype p50 / p95 in milliseconds.

| Conflicting windows | Rebind writer hold | Concurrent writer acquisition | Concurrent append through COMMIT | Heartbeat RPC |
| ---: | ---: | ---: | ---: | ---: |
| 0 | 0.0 / 0.0 → 0.0 / 0.0 | 2.079 / 2.785 → 1.988 / 2.969 | 3.775 / 4.895 → 3.681 / 4.979 | 5.749 / 7.342 → 5.448 / 7.653 |
| 1 | 221.402 / 238.823 → 3.391 / 4.662 | 203.36 / 224.139 → 1.682 / 2.861 | 205.627 / 226.574 → 3.275 / 5.264 | 236.204 / 257.55 → 13.145 / 16.57 |

Under one conflicting window, baseline Heartbeats each read 30,003
history rows. The prototype executed one suffix query returning zero
rows in each measured Heartbeat. Both versions took one rebind writer
transaction per conflicting Heartbeat, and zero in the control.
The probe's acquisition phase overlapped the rebind hold on
36/60 baseline pairs and
4/60 prototype pairs.

| Condition | Baseline block p95, hold / acquisition | Prototype block p95, hold / acquisition |
| --- | --- | --- |
| 0 windows | 0.0 / 2.569 and 0.0 / 3.72 | 0.0 / 3.419 and 0.0 / 2.925 |
| 1 windows | 239.729 / 224.139 and 228.045 / 224.482 | 5.41 / 3.776 and 4.391 / 2.861 |

The short PostgreSQL query returned p50 / p95 of
1.376 / 2.243 ms on the baseline
and 1.475 / 2.313 ms on the
prototype.

## Decision

Adopt the shared history change for conflicting window Heartbeats. The
writer hold and concurrent acquisition improvements exceeded control
variation on the 30,003-Event fixture.
The change applies when the proof required for a rebind is missing.
It reads the committed prefix and any new Event suffix inside the
writer, rechecks the seat and placement, and uses the existing notice
logic. Successful rebinds follow the original path. On a cache miss,
the first conflicting Heartbeat reads the same Event range once and
does extra work to build the cache entry while holding the writer.
The cold hold time remains unmeasured.

The focused verification ran the two verified rebind tests and the
three pending-window notice tests across SQLite and PostgreSQL 19.
The measured Heartbeats had no Tasks eligible for a blocked-input notice.
The focused tests exercise notice behavior separately.
The controlled overlap measures the cost of this contention. Estimating
its incidence in daily use requires observation of actual overlap and
conflicting seats.

## Revisit conditions

If the implementation changes, repeat the same controls and
conflicting-window comparison and require a 20 ms p95 reduction for
both writer hold and concurrent acquisition beyond the control
spread. Check an eligible blocked Task notice if changing the
eligibility, routing, or wake path.

## Original artifacts

The restricted logs and harness are available from the maintainers
by their checksums. Apply the matching instrumentation to the
recorded baseline and use the ignored `audit_j43_latency` test.
Apply the prototype patch for the second arm.

| Artifact | SHA-256 |
| --- | --- |
| Baseline binary | `6384f3bf761993efc44ee88d4e5175af6ef80b1d355ce553a41c167c8e3a02c6` |
| Prototype binary | `281a83ca49371e7ee5381fbad75ae7c68f0a0dea66ac43dda1db72027d90bf19` |
| Stopped fixture build | `4a0dbc1d15790b56bac37bf9de6e6c3d1c067a2b138858f97200599d705f259d` |
| Stopped fixture seed | `5903ca86dda1477e3fa4a5839f843f989fe7979f7bfe07eecdbf8f3d8349e6a7` |
| Baseline run | `aee57b56531b7c3bc2536e1cfc675df748fb1b4514454d7b8ac57f74c9171a22` |
| Prototype run | `a1522c570ac5d6d50fd70e0fb29030aac179771d52ba29f16072081b00d716f1` |
| Instrumentation | `68e7742cd564fc2c09e87c6f410db4d11497b6f4f4b3c9a0d8ac288890a33a3f` |
| Prototype source patch | `75a9589b4bf15a5efdb83ea5a2fb8d64fe2b9770afd9af1459ad4aa62858933e` |
