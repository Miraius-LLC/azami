# Tasks

## 1. Explain renewal failure and exit

- [ ] 1.1 Carry typed expiry and other renewal failures with the last observed stage and bounded timing evidence. Exercise expiry during writer acquisition, COMMIT wait after a successful body, and ROLLBACK wait after a failed body using deterministic fixtures. Verify stage attribution, uncertainty about an unacknowledged COMMIT, an earlier database error, and slow renewal within budget.
- [ ] 1.2 Emit the initiating record before draining and preserve it through secondary drain or retirement failures. Verify terminal and JSON diagnostics, actual process exit 1, and normal signal shutdown in disposable fixtures.
- [ ] 1.3 Run existing SQLite and disposable PostgreSQL mixed-reader tests to verify the expiry fence, monotonic activation, and incompatible reader rejection.

- [ ] 1.4 Build a disposable Azami image using the repository Dockerfile and run its exec-form entry point with an isolated database. Trigger the same fatal renewal path in a directly supervised Azami child and in the container. Compare the child's wait status with `docker wait` and the container's `die` event `exitCode` for the recorded container ID and time window. Verify exit 1 and the matching typed diagnostic. Record the image identity and all three observations.

## 2. Report readiness and Worker recovery

- [ ] 2.1 Carry allowlisted readiness reasons through the existing loopback probe. Verify expiry versus draining, probe timeout and error, listener loss, replacement readiness, and old or unknown headers without changing the current readiness deadline or exit codes. Cover a non-default AZAMI_HEALTH_PORT that overrides the file and an in-container probe that reaches that effective port.
- [ ] 2.2 Explain process, provider, and connection evidence in existing Worker status and guide users to existing logs when connection evidence is unknown. Cover a still-running Worker through loss and reconnect using disposable fixtures. Preserve existing foreground notices.
- [ ] 2.3 Document how to read the fatal event, inspect bounded Docker die history by container ID, and confirm server readiness in the target environment and Worker recovery separately. Explain the limits of these signals and leave unattended recovery for a later decision informed by shutdown frequency and impact.

## 3. Verify the implementation

- [ ] 3.1 Run strict OpenSpec validation, focused diagnostic and CLI tests, and the workspace check. Record the actual backend coverage, failures, and skips.
