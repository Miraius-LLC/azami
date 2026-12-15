# Tasks

## 1. Explain renewal failure and exit

- [x] 1.1 Carry typed expiry and other renewal failures with the last observed stage and bounded timing evidence. Exercise expiry during writer acquisition, COMMIT wait after a successful body, and ROLLBACK wait after a failed body using deterministic fixtures. Verify stage attribution, uncertainty about an unacknowledged COMMIT, an earlier database error, and slow renewal within budget.
- [x] 1.2 Emit the initiating record before draining and preserve it through secondary drain or retirement failures. Verify terminal and JSON diagnostics, actual process exit 1, and normal signal shutdown in disposable fixtures.
- [x] 1.3 Verify the expiry fence, monotonic activation, and incompatible reader rejection on SQLite and disposable PostgreSQL. The CI test `postgres_reader_expiry_reports_writer_wait_and_preserves_codec_gate` exercises the PostgreSQL advisory lock and typed expiry with old and new readers registered together. See the verification record below.

- [ ] 1.4 Build a disposable Azami image using the repository Dockerfile and run its exec-form entry point with an isolated database. Trigger the same fatal renewal path in a directly supervised Azami child and in the container. Compare the child's wait status with `docker wait` and the container's `die` event `exitCode` for the recorded container ID and time window. Verify exit 1 and the matching typed diagnostic. Record the image identity and all three observations.

## 2. Report readiness and Worker recovery

- [ ] 2.1 Carry allowlisted readiness reasons through the existing loopback probe. Verify expiry versus draining, probe timeout and error, listener loss, replacement readiness, and old or unknown headers without changing the current readiness deadline or exit codes. Cover a non-default AZAMI_HEALTH_PORT that overrides the file and an in-container probe that reaches that effective port.
- [x] 2.2 Explain process, provider, and connection evidence in existing Worker status and guide users to existing logs when connection evidence is unknown. Cover a still-running Worker through loss and reconnect using disposable fixtures. Preserve existing foreground notices.
- [x] 2.3 Document how to read the fatal event, inspect bounded Docker die history by container ID, and confirm server readiness in the target environment and Worker recovery separately. Explain the limits of these signals and leave unattended recovery for a later decision informed by shutdown frequency and impact.

## 3. Verify the implementation

- [x] 3.1 Run strict OpenSpec validation, focused diagnostic and CLI tests, and the workspace check. Record the actual backend coverage, failures, and skips.

## Verification record

- SQLite renewal fixtures passed for both pending transaction finish branches, an earlier database error, renewal within the budget, and reader compatibility across Event activation. The PostgreSQL variants require a disposable server and were not run.
- A directly supervised Azami binary with temporary SQLite and loopback listeners returned exit 1 and the typed lease-expiry diagnostic in terminal and JSON modes after the fixture reader row was removed. A normal SIGTERM returned exit 0. The terminal/log capture fixture was adjusted to account for the startup identity record before the diagnostic.
- The container termination comparison (1.4) and the in-container readiness probe (2.1) remain release checks to complete before formal publication.
- The local readiness checks covered the environment port override, typed and unknown reasons, and readiness loss and recovery. The in-container probe and container termination comparison were not run. No disposable Docker backend was used.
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
- The container exit comparison and in-container readiness probe still need
  execution for tasks 1.4 and 2.1.

## 4. Retry known transient renewal acquisition failures

- [x] 4.1 Retry only classified acquisition failures within the confirmed lease, retain fatal failure guidance, and verify recovery and expiry on SQLite and PostgreSQL.

Focused renewal verification passed 13 SQLite cases and 4 disposable
PostgreSQL 19 cases. The SQLite CLI smoke test preserved exit 1 and the
initiating diagnostic when retirement failed. A disposable PostgreSQL server
run observed a writer lock timeout, kept the same process and reader
registration, and passed readiness after renewal succeeded. The workspace
check was left to integration.
