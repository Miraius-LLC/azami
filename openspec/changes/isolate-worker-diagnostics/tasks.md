## 1. Worker diagnostic path

- [ ] 1.1 Add the bounded whole-record queue and single off-thread writer.
  Implement priority retention, omission accounting, and discard on writer
  setup or write failure.
- [ ] 1.2 Route connection, Delivery, observation, and Receipt diagnostics
  and the final operational failure report through the producer. Audit
  downstream callbacks for synchronous diagnostic writes or stderr lock
  acquisition. Preserve existing rendering, protocol effects, and codes.
- [ ] 1.3 Wire the shared exit deadline through the Worker writer and macOS
  managed log teardown. Keep the foreground notice path and startup
  validation separate.

## 2. Disposable verification

- [ ] 2.1 Assert the exact original records, sampling, and relative order
  with a draining sink. Saturate by record count and by bytes and verify
  priority eviction, oversized record handling, whole-record loss, the
  omission count after recovery, and unchanged exit codes on write error.
- [ ] 2.2 Run a child using the actual Worker connection loop against a
  disposable scripted peer and fake provider. Prefill a private stderr pipe
  and hold its reader open without draining. Synchronize on a writer entering
  the blocked write. While it is blocked, exercise a diagnostic on the
  Delivery path and observe its protocol outcome, a subsequent Delivery,
  and heartbeats. Disconnect the peer and verify reconnect and renewed
  heartbeat or delivery on the new subscription before releasing the sink.
- [ ] 2.3 Request graceful termination while the private sink remains
  blocked. Assert that the peer observes operational cleanup and that the
  child exits within the diagnostic budget plus explicit test harness
  tolerance. Cover both a healthy drain with pending records and a stalled
  macOS managed downstream writer without launchd. Use a controlled blocking
  Write fixture for file stalls and a separate lock holder for stderr lock
  contention. Bound child and peer lifetimes with watchdog cleanup.
- [ ] 2.4 Verify unaffected foreground notices, JSON failure output under
  ordinary output conditions, and managed log rotation. Use temporary paths
  and fake credentials throughout, with no access to a live Azami deployment
  or provider. Run focused Worker and executable checks, workspace checks,
  and OpenSpec strict validation. Record any unexecuted platform cases.
