# Tasks

## 1. Keep live state while checking the candidate

- [ ] 1.1 Extend the existing pinned-image probe to verify the saved deployment, authenticated enrollment and an initial provider snapshot. Test that a successful or failed probe cannot change the active Server generation or publish an observation.
- [ ] 1.2 Keep the single-process Worker on the current registration and spool. Stage the legacy child bridge and test a normal managed install with the previous host, followed by the next ordinary service start with the same Node and one process. Cover a stopped registration and Windows foreground startup.

## 2. Transfer intake and recover locally

- [ ] 2.1 Close new input with the existing retirement fence and reach the accepted-Receipt quiescent point before dropping any old input state. Test an accepted hook finishing at the boundary, a timed-out drain, and a Server refusing or losing the retirement reply.
- [ ] 2.2 Implement safe descriptor transfer, normal log restoration, and reopening the same durable spool. Verify unchanged PID and socket inode, exclusive lock ownership, and timely ACKs on both Unix systems. Cover a blocking log sink and an inherited endpoint that fails ownership or format verification.
- [ ] 2.3 Restore the previous verified image once on a handled early startup failure, and identify the verified old image for deliberate restart after unhandled failure. Test an OS exec error, candidate crash, hung candidate, fallback success and failure, and release of the superseded image after confirmed readiness. Document the status and recovery outputs in the existing platform service guides.

## 3. Reconcile and confirm delivery

- [ ] 3.1 Connect a fresh Worker generation and publish observations before opening input. Test continued intake while the Server is unavailable, reconnect from the saved provider endpoint, and a window which changes identity during replacement.
- [ ] 3.2 Reuse direct delivery's unresolved-outcome contract without adding an updater retry rule. Test two real Codex submissions losing their replies, the same IDs/reference across restart, no duplicate input, and unrelated windows making progress while either case is still unknown.
- [ ] 3.3 Confirm or leave activation pending using the current manager identity, local intake and fresh admission state. Test a lost installer reply, repeated install, and retained logs and build records.

## 4. Accept the combined behavior

- [ ] 4.1 Record matched measurements and fault runs on macOS and Linux using the thresholds in design.md, including steady and peak Worker memory, local Receipt interval and end-to-end Message, Task and Report latency. Document failures and unexecuted scenarios as evidence.
- [ ] 4.2 When the supported incoming versions no longer require the legacy bridge, remove superseded managed host, bridge and Receipt relay code. Record gross additions and deletions for each stage and verify net production code decreases with all accepted scenarios retained.
