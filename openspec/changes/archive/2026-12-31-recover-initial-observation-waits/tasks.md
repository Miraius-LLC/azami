## 1. Recovery

- [x] 1.1 Reproduce the delay with four Tasks and a fixed recovery clock.
- [x] 1.2 Use the existing observation wake and resume the scan after the checked Task.
- [x] 1.3 Verify that each original Task has exactly one successor after observations return.
- [x] 1.4 Compare the registered scan position and fourth offer on SQLite and PostgreSQL with 4,762 earlier registrations.

## 2. Integration verification

- [x] 2.1 Verify that separate waiting positions survive cancellation and intermittent observations, and that recovery issues no extra queries when no waits are known.
- [x] 2.2 Verify that earlier offers and cancellation notices unblock waiting Tasks, and that unanswered read-only checks retain their retry path.
- [x] 2.3 Run the integrated Server, storage, and Formation checks. SQLite passed all 563 tests and the separate 600-second run. PostgreSQL 19 passed 187 of 188 tests. Doctests and Clippy exited successfully.
- [x] 2.4 Rerun the PostgreSQL 19 600-second soak after fixing the cancellation reservation race. The earlier run ended at 77 seconds with `WorkerDeliveryConnectionExpired`. The integrated `8464c99fc` run passed with 420 offers, zero missing or duplicate offers, and zero offers beyond five seconds. See the [soak and replacement controls](../../../../docs/experiments/server/observation-recovery-soak.md).
