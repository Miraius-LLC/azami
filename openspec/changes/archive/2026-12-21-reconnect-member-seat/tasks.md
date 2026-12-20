# Tasks

## 1. Verify local caller and exit evidence

- [x] 1.1 Capture the canonical pane and foreground with the Herdr kernel peer stamp from the same connection. Store the original stamp in the bounded history. Reject a Herdr swap between reads even when the pane ID matches. macOS Herdr checks passed, 4 tests, exit 0.
- [x] 1.2 Verify local CLI ancestry and the current registration, including a markerless call with one match. Recheck the peer, pane, Claude generation and binding before sending. The Linux live test passed a markerless request, 1 test, exit 0. The same-process binding switch passed within the 5 Linux Herdr tests, exit 0.
- [x] 1.3 Distinguish alive, ended and unknown on macOS and Linux. Require exit for all matching recorded launches. Herdr reconnect checks passed on macOS and Linux, 4 and 5 tests respectively, exit 0. Linux also asserted that a newer exit does not override an older live launch.

## 2. Recover one placement and report its outcome

- [x] 2.1 Add a dedicated reconnect entry to the shared writer, limited to one seat on the same Node and pane. Pin the old Event and current destination revision and connection through commit. SQLite and PostgreSQL each passed 1 contract test, exit 0, covering competing claims, cross-pane refusal, notice handoff and input fencing.
- [x] 2.2 Use the current authenticated Worker's retained launch history. The Linux live test passed after changing the Server connection generation of the same Worker process, 1 test, exit 0. The Herdr eviction test and both Ledger contracts covered incomplete and missing history.
- [x] 2.3 Add the CLI and typed reason-specific guidance. The lost Worker-to-CLI reply test passed within the 10 Worker checks on each platform, exit 0. Both Ledger contract tests passed successor lookup by the original Command ID and refused another caller and intent.
- [x] 2.4 Verify managed host reply correlation with a delayed write and a lookup using the same Command ID. Check mixed managed protocol versions, the CLI's guidance after an empty local reply, and open Task guidance after success. The regression failed on the old host and all five focused checks passed with the fix on macOS.

## 3. Verify the public workflow

- [x] 3.1 In a disposable Herdr session and Ledger, recover a coordinator and a Member after Claude restarts, including an abrupt exit. The macOS and Linux integration tests passed, 1 test per platform, exit 0. Both Ledger contracts verified that ambiguous Team selection causes no move.
- [x] 3.2 Update seated command help and guidance for same-pane reuse, limits and fallback. The workspace check passed on Linux for `b5b8373e`, exit 0. Strict OpenSpec validation passed, exit 0.

[Verification record](verification.md).
