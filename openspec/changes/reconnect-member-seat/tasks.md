# Tasks

## 1. Verify local caller and exit evidence

- [x] 1.1 Capture the canonical pane and foreground with the Herdr kernel peer stamp from the same connection. Store the original stamp in the bounded history. Reject a Herdr swap between reads even when the pane ID matches. macOS Herdr checks passed, 4 tests, exit 0.
- [ ] 1.2 Verify local CLI ancestry and the current registration, including a markerless call with one match. Recheck the peer, pane, Claude generation and binding before sending. Refuse a same-process binding switch that could transfer the seat to another conversation.
- [x] 1.3 Distinguish alive, ended and unknown on macOS and Linux. Require exit for all matching recorded launches. Herdr reconnect checks passed on both platforms, 4 tests each, exit 0. Linux also asserted that a newer exit does not override an older live launch.

## 2. Recover one placement and report its outcome

- [ ] 2.1 Add a dedicated reconnect entry to the shared writer, limited to one seat on the same Node and pane. Pin the old Event and current destination revision and connection through commit. Cover competing claims, a cross-pane request, notice handoff and input fencing on both Ledger backends.
- [ ] 2.2 Use the current authenticated Worker's retained launch history. Test a successful Server reconnect with the same Worker process and refusal after Worker replacement or eviction leaves no old observation.
- [ ] 2.3 Add the CLI and typed reason-specific guidance from the spec. Generate the Command ID before the local send. After a lost Worker-to-CLI reply, verify the current successor can look up the result without old evidence. Refuse disclosure to another caller or for another intent.

## 3. Verify the public workflow

- [ ] 3.1 In a disposable Herdr session and Ledger, recover a coordinator and a Member after plain Claude restarts, including an abrupt exit. Verify that ambiguous Team selection causes no move.
- [ ] 3.2 Update seated command help and guidance for same-pane reuse, limits and fallback. Run the workspace and strict OpenSpec checks.

[Verification record](verification.md).
