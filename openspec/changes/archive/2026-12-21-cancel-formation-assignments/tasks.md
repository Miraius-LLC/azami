## 1. Cancellation

- [x] 1.1 Reproduce the missing CLI recovery using identical SQLite and PostgreSQL fixtures.
- [x] 1.2 Implement cancellation, authorization, transactional replay and reader gating.
- [x] 1.3 Expose the authenticated CLI and document recovery and Run end.
- [x] 1.4 Verify the failure and success paths on both database backends.

## 2. Cancellation visibility and verification

- [x] 2.1 Return cancellation state and reason in authorized inbox and status reads.
- [x] 2.2 Document cancellation and the credential rejection diagnostic.
- [x] 2.3 Verify cancellation prevents input admission and replacement offers.
