+++
date = "2026-12-31"
topic = "worker"
trial_kind = "latency"
title = "Separate old Message rechecks from fresh input after reconnection"
status = "Adopted"
reason = "Both simulated routes started fresh input with zero virtual wait while preserving FIFO and checking every old offer."
anchor = "preregistration"
revisit = "Repeat the same Worker scheduling fixture and check fresh input order when the read-only provider fails to respond."
+++

## Preregistration

Measure at the real Worker scheduler in
`apps/worker/src/connection/direct.rs` on baseline `e8d1d899b`.
Put 1, 9, or 24 old Message offers for one pane ahead of two fresh
Messages. Use a fake provider for each delivery route. Return after
100 ms, 400 ms, or a 30-second timeout. Use a paused Tokio clock, and
measure from arrival of the first fresh offer to the simulated start of
fresh input. The gate holds all old checks until the fresh offers arrive.
Keep the two fresh offers in order, run each input once, never submit old
input, and permit at most one old check per pane at a time.

Adopt the change only if the baseline loses the input slot to a check
and the candidate keeps new input independent of the artificial delay.
Compare the same virtual workload with
`cargo test --locked -p azami-worker --lib reconnect_queue -- --nocapture`.
One sample per cell per invocation verifies the scheduling invariant.
The fixture uses fixed virtual delays and does not measure real App
Server or transcript response time. Report bootstrap or fixture failures
separately from the predicted scheduling assertion.

## Conditions

Native Apple Silicon development host, locked debug build and a dedicated
target directory. The shared build runner limits competing jobs. Tokio
virtual time controls the fixture and removes host-time variability from
the scheduled waits. The fake endpoint reports the selected route and
does not connect to an actual agent, window or transcript. The sample
starts after all old reconnect offers have become eligible and before
their simulated responses. It excludes the existing reconnect grace and
saved Receipt probe before that point. A simulated timeout spends
30 seconds of virtual time per old check. It is not an observed provider
timeout.

## Results

Both baseline invocations failed the intended assertion with exit 101.
All 18 measurements matched across the two invocations.

| Old offers | 100 ms response | 400 ms response | No response |
| ---: | ---: | ---: | ---: |
| 1 | 0.1 s | 0.4 s | 30 s |
| 9 | 0.9 s | 3.6 s | 270 s |
| 24 | 2.4 s | 9.6 s | 720 s |

Both fake routes produce the same baseline waits. Each run attempts
every old read once and keeps at most one active per pane. There are
two fresh input starts in the expected order and zero old input starts.

The candidate reached zero virtual wait in every cell on both runs.
It retained both fresh starts in FIFO, kept old input starts at zero,
and finished every old read within the same one-read-per-pane limit.
The comparison used 18 cells and two samples per revision, with zero
repeated-run spread. Exit changed from 101 to 0. The latency result is
independent of the machine in this virtual fixture. Real provider
and end-to-end latency were not measured.

## Decision

Leaving only Receipts for Messages whose notification already started
would reduce the number of checks. It would still leave any unnotified
old offer ahead of fresh input. The one-offer control measures that
remaining cost. It also would no longer check provider history for
an original input whose Receipt never arrives. Adopt the bounded read-only lane to retain that recovery option.
The queue control added in the candidate applies to ordinary retransmitted
Unix Messages with a reference. A fresh Message cannot enter that lane.
The scoped Worker reconnect suite passed 23 tests, and both Claude
receipt and no-replay controls passed.

## Revisit conditions

Use the same scheduler entry point with the same virtual delays. Require
zero virtual wait from the old reads, unchanged FIFO for fresh input,
and no second input for the original Delivery. Measure real provider
response times separately if those become the bottleneck.

[Normalized original samples](message-reconnect-input-order.tsv) SHA-256 `4273e5de9472540e594eb383754f8c496ec3b2d9407390b3263fbcfd68b26799`.
