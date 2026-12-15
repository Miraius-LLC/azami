+++
date = "2026-12-15"
topic = "herdr"
trial_kind = "latency"
title = "Choose a Herdr observation snapshot cadence"
status = "Adopted"
reason = "Both 30-pane cohorts fit the five-second cadence thresholds."
+++

# Herdr observation snapshot cadence

## Preregistration

Measure one complete `session.snapshot` request over a fresh local socket,
at the same entry point as `plugins/herdr/src/observation.rs`'s
`read_snapshot`. Measure request-to-complete-JSON wall time, wire bytes, and
aggregate Herdr server CPU using process CPU time over sampled phases. Snapshot
load divided by interval is an estimate, not a direct measurement of the
continuous Worker or of contention with Delivery.

Use Herdr 0.9.5 in a private headless session with cleared environment,
configuration, runtime and home directories. Populate 30 quiet interactive
shell panes, one per workspace, without launching agents. Validate that every
successful response returns exactly 30 panes and the same pane IDs. Record
the binary digest, OS, CPU, load and whether other work was queued. The
Azami baseline is `1814e0d`; the same Herdr binary serves all cohorts.
There is no Azami binary comparison because the chosen interval does not
change the RPC. Preserve the raw numeric samples.

Discard five declared warm-ups. Collect two cohorts of 60 sequential Bun
Unix socket requests, each paired with a same-duration idle CPU control.
Reverse phase order for the second cohort using the first request phase
duration for its idle control; record actual durations and process CPU
deltas. Use paired cohorts as the A/A check and snapshot versus idle as the
CPU comparison. Stop for a wrong pane count, protocol failure or an
unisolated endpoint. Allow at most five seconds for each request.

Choose five seconds if both p95 values are at most 20 ms and gross Herdr CPU
is at most 2 ms per snapshot in each cohort. Choose ten seconds if both p95
values are at most 100 ms and CPU is at most 10 ms per snapshot in each
cohort. Otherwise retain 30 seconds. These are local screening thresholds,
with no inference about large agent output, other machines, or end-to-end
delivery latency. Within an established healthy subscription, the selected
interval plus the existing two-second read budget bounds provider detection
of a persistent silent change. The server projection adds report transport.

## Conditions

The fixture ran on an Apple M5 Pro with 18 logical CPUs, macOS 27.3 and
Bun 1.4.5. Load averages before the run were 7.64, 11.39 and 10.84.
The local heavy-check queue admitted the run without waiting. Other
host activity was not controlled. Herdr 0.9.5 binary SHA-256 was
`b077adc578c6792dee34731cb5159a9cb64aa1afa32f8ffc4de7c79929a3b6b0`.
The same binary and quiet pane set served both cohorts. The Azami candidate
changes the cadence in `plugins/herdr/src/observation.rs:29` on top of
`1814e0d`. The benchmark drives its provider RPC entry point in
`read_snapshot` directly without running an Azami binary.

To reproduce, start `herdr --session azami-snapshot-test server` in a
fresh environment with private HOME and XDG config, data, state, cache,
and runtime directories, then validate the socket path from
`herdr --session azami-snapshot-test status server --json`. Create enough
workspaces using `workspace create --cwd <fixture-home> --label <label>
--no-focus` to bring the pane count to 30. For each timed operation,
start a Bun Unix socket connection and send the newline-terminated request
`{"id":"snapshot","method":"session.snapshot","params":{}}`. End timing
after the complete response is parsed and pane count and IDs are verified.
Calculate each phase's Herdr CPU delta with `ps -p <fixture-pid> -o time=`
before and after the phase. Keep the headless server PID from process
launch and stop only that fixture after the run.

## Results

Two setup attempts stopped before sampling because the status response does
not contain a PID. The fixture then used the headless process PID captured
at launch. All five warm-ups and all 120 registered observations completed.
Every response was 25,701 bytes with an identical pane set. The first warm-up
took 107.69 ms. These samples describe the steady-state cost of opening a
new connection to an already-running Herdr.

| Cohort | Samples | Median | p95 | Max | Gross server CPU per snapshot | Idle CPU and elapsed |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| 1 | 60 | 1.392 ms | 1.781 ms | 3.509 ms | 1.67 ms | 0 ms over 98.1 ms |
| 2 | 60 | 1.288 ms | 1.773 ms | 2.512 ms | 1.17 ms | 10 ms over 98.0 ms |

Gross CPU deltas were 100 ms over 96.7 ms and 70 ms over 82.7 ms,
respectively. CPU counters were quantized to 10 ms. The two p95 values
differed by 0.009 ms. Cohort 2's idle control reused the first cohort's
duration, as registered. The tracked [original samples](observation-snapshot-samples.jsonl)
have SHA-256 `312aeac1a0cd14728506ecdbf0aaaf847775e388c11ac165056e83bb2cd087f0`.

## Decision

Use a five-second cadence. Both cohorts meet the latency and CPU thresholds.
At one snapshot every five seconds, the local estimate from the higher
gross CPU observation is 0.034% of one core and about 5.1 kB/s of response
payload. This estimate is machine- and workload-dependent. On a healthy
subscription with no lifecycle events, a persistent status-only change is
observable by the provider within five seconds plus the two-second read
budget. The server projection adds Worker scheduling and report transport.
End-to-end lag and contention with active agents were not measured.

## Revisit conditions

Repeat the same protocol on the affected machine and representative active
panes if observation latency exceeds the bound on a healthy connection or
snapshot traffic interferes with Delivery. Re-evaluate the interval if the
30-pane p95 exceeds 20 ms or gross CPU exceeds 2 ms per snapshot.
