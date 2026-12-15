## 1. Worker diagnostic path

- [x] 1.1 Add the bounded whole-record queue and single off-thread writer.
  Protect the first queued causal record, reserve the bounded final report
  slot, and implement per-priority omission counts and sink failure handling.
- [x] 1.2 Route connection, Delivery, observation, Receipt diagnostics, and
  final operational results through the producer. Audit callbacks and the
  success/failure result path for synchronous stdout or stderr writes and
  lock acquisition. Preserve normal rendering, protocol effects, and codes.
- [x] 1.3 Capture the shared deadline when transport cleanup completes.
  Pass it through the stopping notice, final output and writer completion,
  and macOS managed log teardown, including Drop. Keep the startup path
  separate.

## 2. Disposable verification

- [x] 2.1 Check original records, sampling, and relative order with a draining
  sink. Saturate by count and by bytes. Verify the first causal record
  survives a flood of priority records, ordinary eviction precedes priority
  eviction, the terminal slot remains available, and the omission event
  reports separate counts. Check oversized reports and sink write errors.
- [x] 2.2 Run a child using the actual Worker connection loop against a
  disposable scripted peer. After the first subscription, fill the shared
  output pipe in nonblocking mode until even a single byte returns
  WouldBlock, then restore blocking mode before sending a Delivery offer.
  Keep the reader open and undrained. Observe the before-write marker on a
  separate control channel and reject an after-write marker. Verify actual
  deferral RPCs for malformed Delivery IDs without contacting an agent
  provider. Verify heartbeat and a new subscription with resumed Delivery
  processing and heartbeat after disconnect.
- [x] 2.3 Request graceful shutdown while the same pipe is full. Observe
  the transport cleanup completion timestamp over the independent control
  channel, and measure cleanup-to-invocation-return against the shared
  500 ms budget plus explicit harness tolerance. Confirm process exit and
  record signal-to-exit separately.
  Exercise a pending stopping notice and managed log drain with test sinks
  to catch fresh or additive timeouts. Use a controlled blocking Write
  fixture for file stalls and a separate lock holder for stderr contention.
- [x] 2.4 Direct stdout and stderr to the same full pipe for separate
  successful JSON and operational failure cases. Keep it undrained until
  the child exits and assert success code 0 and the established failure
  code, respectively. Assert both invocations return within the cleanup
  budget and harness tolerance.
  With draining sinks, compare exact success JSON and ordinary failure
  reports and their stream destinations. Verify unchanged foreground
  notices and managed log rotation. Exercise macOS teardown without launchd.
- [x] 2.5 Use temporary paths and fake credentials, with watchdog cleanup
  for child, peer, and fixtures. Run focused Worker and executable checks,
  workspace checks, and OpenSpec strict validation. Record unexecuted cases.

## Verification

- On macOS, `mise run check` passed with 840 tests passing and 38 skipped.
  Strict OpenSpec validation passed all 49 items. The command surface check
  reported zero findings. An earlier Clippy run caught redundant borrows in
  the pipe fixture, which were corrected before the successful run.
- The disposable child runs the executable invocation through output
  completion and log guard teardown. The peer observes actual deferral
  RPCs and heartbeats before and after reconnect, with the output reader
  open and undrained. The test records cleanup-to-invocation-return and
  trigger-to-process-exit separately. It allows 150 ms of harness tolerance
  for the cleanup-to-return check and asserts the process exit codes for
  both successful JSON and operational failure.
- The closure evidence at develop `b92e5a9` uses
  `full_shared_pipe_preserves_worker_progress_and_success_exit`. The
  pipe stays full and undrained across all four checks.
  - Delivery: the peer observes a deferral for each of two offers after
    the writer enters the blocked write.
    [process_tests.rs:398](../../../../apps/azami/src/worker_output/process_tests.rs#L398)
  - Heartbeat: the peer observes heartbeats for both connection generations.
    [process_tests.rs:404](../../../../apps/azami/src/worker_output/process_tests.rs#L404)
    [process_tests.rs:408](../../../../apps/azami/src/worker_output/process_tests.rs#L408)
  - Reconnect: the first stream closes, then the second subscription
    processes another Delivery.
    [process_tests.rs:405](../../../../apps/azami/src/worker_output/process_tests.rs#L405)
  - Shutdown: SIGTERM leads to the transport-cleaned marker and exit 0.
    The invocation returns within the 500 ms cleanup budget plus 150 ms
    harness tolerance.
    [process_tests.rs:409](../../../../apps/azami/src/worker_output/process_tests.rs#L409)
    [process_tests.rs:168](../../../../apps/azami/src/worker_output/process_tests.rs#L168)
- The closure rerun on macOS used the shared check queue and ran the
  `worker_output` and `worker_notices` tests. All 17 selected tests passed;
  65 tests outside the filter were skipped. Strict OpenSpec validation
  passed all 54 items. The closure rerun did not run the full workspace
  check or Linux tests.
- PostgreSQL, other operating systems, and live service or provider
  acceptance were not run. The managed log and file stall tests use
  disposable fixtures.
