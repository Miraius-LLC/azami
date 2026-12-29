# Tasks

## 1. Explain renewal failure and exit

## 2. Report readiness and Worker recovery

- [x] 2.1 Carry allowlisted readiness reasons through the existing loopback probe. Verify expiry versus draining, probe timeout and error, listener loss, replacement readiness, and old or unknown headers without changing the current readiness deadline or exit codes. Cover a non-default AZAMI_HEALTH_PORT that overrides the file and an in-container probe that reaches that effective port.
## 3. Verify the implementation

## Verification record

- SQLite renewal fixtures passed for both pending transaction finish branches, an earlier database error, renewal within the budget, and reader compatibility across Event activation. The PostgreSQL variants require a disposable server and were not run.
- A directly supervised Azami binary with temporary SQLite and loopback listeners returned exit 1 and the typed lease-expiry diagnostic in terminal and JSON modes after the fixture reader row was removed. A normal SIGTERM returned exit 0. The terminal/log capture fixture was adjusted to account for the startup identity record before the diagnostic.
- The local readiness checks covered the environment port override, typed and unknown reasons, and readiness loss and recovery.
- `mise run check` exited 0 after the initial Clippy rejection for the large error type was fixed. Strict OpenSpec validation passed 46 items. Nextest passed 798 tests with 37 skipped, and doc tests completed.

### Review follow-up

- `renewal_expiry_keeps_typed_exit_when_reader_retirement_fails` passed against a real Azami child process with a disposable SQLite file. A SQLite trigger rejected retirement after expiry. The original lease diagnostic and exit 1 survived, and the cleanup failure appeared separately in the structured log.
- The Nextest PostgreSQL CI filter selected `postgres_reader_expiry_reports_writer_wait_and_preserves_codec_gate` as an ignored test. Its database execution remains pending in the disposable PostgreSQL CI job.
- The follow-up `mise run check` exited 0. OpenSpec strict passed 46 items and Nextest passed 799 tests with 37 skipped.

### Disposable PostgreSQL follow-up

- At `fd5af6c6`, all 31 cases in the CI Nextest PostgreSQL selection passed in
  14.017 seconds on disposable PostgreSQL 19.0. The passing tests include
  `postgres_reader_expiry_reports_writer_wait_and_preserves_codec_gate`,
  `postgres_reader_activates_only_versions_supported_by_live_readers` and
  `postgres_retired_reader_stops_serving_and_cannot_be_renewed`.
- At `e6013402c`, the in-container readiness probe returned Ready and exit 0
  at the environment-selected port. Without the override, the configured
  port returned exit 4 with `listener_unreachable`. The candidate's Linux
  suite covered the typed reasons and recovery checks for 2.1.
- The direct child returned exit 1 for fatal renewal. Its comparison with
  `docker wait` and the same container's `die` event is still pending under
  [next-release verification](../../../../docs/roadmap/v0-0-3.md#next-release-verification) (1.4).

## 4. Retry known transient renewal acquisition failures

Focused renewal verification passed 13 SQLite cases and 4 disposable
PostgreSQL 19 cases. The SQLite CLI smoke test preserved exit 1 and the
initiating diagnostic when retirement failed. A disposable PostgreSQL server
run observed a writer lock timeout, kept the same process and reader
registration, and passed readiness after renewal succeeded. The workspace
check was left to integration.
