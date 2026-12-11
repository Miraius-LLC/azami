## 1. CLI failure contract

- [x] 1.1 Add the failure enum and shared terminal and serializable report.
- [x] 1.2 Route arguments and existing command failures through the executable boundary.
- [x] 1.3 Verify the failure classifications exercised by current
  commands and the shared terminal and JSON rendering.

The remaining executable coverage from tasks 1.2 and 1.3 is tracked in
[define-work-check-failures](../define-work-check-failures/tasks.md).
The existing report type and renderer from task 1.1 stay here.

## 2. Ledger connection failures

- [x] 2.1 Classify startup and migration connection failures for PostgreSQL and SQLite.
- [x] 2.2 Expose the redacted cause, retry safety, and recovery guidance in the CLI and server log.
- [x] 2.3 Verify both backends, including authentication, TLS, reachability, and redaction.
