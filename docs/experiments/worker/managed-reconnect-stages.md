+++
[[trials]]
date = "2026-12-18"
topic = "worker"
trial_kind = "latency"
title = "Measure managed Worker reconnection stages"
status = "Adopted"
reason = "Remove one retirement check RPC from ordinary managed reconnection while preserving the replacement check and fresh observation."
revisit_when = "Compare matched graceful restarts with the same provider, admissions, and Ledger."
anchor = "results"

[[trials]]
date = "2026-12-18"
topic = "worker"
trial_kind = "diagnosis"
title = "Observe steady-state Member read deadlines"
status = "On hold"
reason = "No Team show probe timed out. The Member seat lacked permission to sample successful Team Directory reads."
revisit_when = "Run the same three Team Directory probes for two minutes from an authorized coordinator seat outside a replacement window."
anchor = "steady-state-read-probes"
+++

## Preregistration

Determine whether a new generation waits for the periodic provider comparison
or for another operation before its first observations and Delivery admission.
Measure subscribed-to-first-snapshot-acknowledged and
snapshot-acknowledged-to-reopened in a managed Worker child. Keep the same
fresh snapshot, generation checks, Receipt attachment, and heartbeat.
Target `apps/worker/src/connection.rs:441` and
`apps/azami/src/managed_worker.rs:1753`.

Use a local disposable SQLite Ledger and two successive instances of the
real Server at the same loopback origin, with the same real managed Worker
host and child and the Unix-socket Herdr fixture from
`apps/azami/tests/worker_receipts.rs`. The fixture supplies an empty stable
snapshot. Gracefully stop the first Server, restart it with the same Ledger,
and observe the next admitted generation. Run two A/A pairs and two A/B
pairs where available, serially, alternating A/B order. The baseline is
`c68c92c2`. Keep failed attempts and cap each phase at 20 seconds. The
criterion is removal of at least one unnecessary synchronous RPC from an
ordinary managed reconnect without eliminating the replacement preflight or
changing observation, Receipt, or generation authority. Only claim a local
latency effect larger than the measured A/A spread. The fixture cannot
establish the cause of prior deployment outages.

Separately, run three copies of an ordinary Member Team list probe for
120 seconds at 300 ms between calls per loop and the existing CLI deadline,
with no planned Server replacement. Record only timing and error counts.
This observation estimates the presence of deadlines during steady work.
It is not a control for the isolated reconnect fixture.

## Conditions

The paired trial ran on an Apple M5 Pro with 18 logical CPUs, macOS
27.3 and Rust 1.100.1. The development profile used two Tokio threads in
the local Server, a loopback HTTP origin and a disposable SQLite Ledger.
The host's one-minute load was 17.52–17.64 during the six runs. There was
background activity. No other fixture or build ran between the pairs.
The stable provider returned the same empty snapshot on a private Unix
socket. Each run used a fresh fixture and ignored the initial generation
as a warm-up. The real Server received SIGTERM and the replacement
reopened the same database and origin. The managed child stayed running.
The test verified that the same child and Receipt socket survived and
that the host admitted the new generation.

The baseline was `c68c92c2` with temporary timing instrumentation. The
candidate used that baseline plus this commit's change to
`apps/azami/src/managed_worker.rs` and identical instrumentation. A
temporary variant of
`managed_worker_replaces_child_after_installer_disconnect_and_preserves_receipt_socket`
ran the same host and fake provider without invoking the installer after
the initial generation. It used the existing `ReceiptServerProcess` helper
to stop and start the Server twice. The measurement command was
`cargo test --locked -p azami --test worker_receipts measure_managed_rejoin_stages -- --exact --nocapture`.
Child-side monotonic timestamps bracketed successful subscription receipt,
first snapshot ACK, and completion of `allow_input`. This includes the
managed host's opening confirmation and heartbeat. It excludes transport
time before the subscription response reaches the child. A preliminary
fixture run completed two restarts. The initial snapshot ACK took 0.765
and 0.785 ms, followed by 1.652 and 2.220 ms to reopen. A subsequent
harness rebuild failed
borrow checking before sampling and was corrected before the six paired
runs.

## Results

All 12 paired restarts passed. The corresponding A/A pairs differed by
0.031 and 2.324 ms to reach the first snapshot ACK and by 0.480 and
0.256 ms from ACK to admission. A/B compared runs 3 and 4, and B/A runs 5
and 6, pairing the corresponding restarts. Every A/B or B/A pair saved
0.858–2.600 ms in the stage affected by the change.

| Child-side stage | A, 8 restarts | B, 4 restarts |
| --- | ---: | ---: |
| Subscribed to snapshot ACK, range and median | 0.881–3.210 ms, 1.111 ms | 0.995–1.360 ms, 1.211 ms |
| Snapshot ACK to admission, range and median | 1.465–3.332 ms, 2.642 ms | 0.607–0.773 ms, 0.749 ms |
| Snapshot ACK to admission, p95 / p99 | 3.332 / 3.332 ms | 0.773 / 0.773 ms |

The nearest-rank tails describe these small samples. See the
[original stage timings and executable digests](managed-reconnect-stages.jsonl).
The stage data SHA-256 is
`9f3ce541a4ede4a16f12abe0f22ded6167984e33f32ccc34685a969b05c163cc`.

### Steady-state read probes

The independent steady-state Team Directory probe completed 71 calls,
all refused because the Member seat lacked directory authority. It did
not sample successful directory reads. No call hit the deadline in this
attempt. A concurrent local build overlapped part of the sample.
A supplementary Team show probe used the same Member seat, concurrency,
window, and interval with an authorized explicit Team scope. All 232 calls
succeeded, with p50/p95/p99 of 1164/2195/2470 ms and a maximum of 2646 ms.
No replacement was scheduled and the local Worker logged no disconnect or
reconnect in either window. Team show shares
Formation entry preparation with Team list, and executes a different
read. The result leaves the successful Team Directory baseline
unmeasured for this seat. The [normalized probe timings](managed-reconnect-steady.jsonl)
omit identifiers and payloads. Their SHA-256 is `8a62970faf2486e0a47fb4e3688b96311c9fcdf0ad4a224aabeb0a463df0f84b`.


## Decision

Skip the retirement capability check when the managed child was started
outside a Worker replacement. Its ordinary reconnect previously ignored
the check's result. The replacement child still runs the same check. The
Worker still sends a fresh snapshot immediately after subscribing. The
five-second provider cycle starts after creating the initial snapshot.
Receipt binding, admission confirmation, and the heartbeat remain
required for reopening.

The RPC count is independent of the machine. The time saved is dependent
on the deployment and measured here only on loopback. The fixture does
not explain multi-second recovery intervals in an operational Server
replacement.

## Revisit conditions

Repeat with a representative pane set and PostgreSQL before applying local
timings to a deployment.
