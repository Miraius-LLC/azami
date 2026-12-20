# Tasks

## 1. Single-process service and planned initial conversion

- [x] 1.1 Start the managed service with the existing single-process connection and durable Receipt paths. Retain saved launch settings including PATH. Verify a real managed start has one Worker, can receive and recover already-saved Receipts, and preserves one input per Delivery in the covered paths.
- [x] 1.2 Retire the parent-child activation path and document the one-time planned conversion separately from v0.0.2 migration. Verify an install over a running legacy host does not change its process and explains the planned restart. Verify a stopped registration, then report matched Linux PSS and the macOS candidate footprint with the coverage limits.

## 2. Preflight, transfer intake and recover locally

- [ ] 2.1 Extend the existing pinned-image probe to verify the saved deployment, authenticated enrollment and an initial provider snapshot. Test that a successful or failed probe cannot change the active Server generation or publish an observation.
- [ ] 2.2 Close new input with the existing retirement fence and reach the accepted-Receipt quiescent point before dropping any old input state. Test an accepted hook finishing at the boundary, a timed-out drain, and a Server refusing or losing the retirement reply.
- [ ] 2.3 Implement safe descriptor transfer, normal log restoration, and reopening the same durable spool. Verify unchanged PID and socket inode, exclusive lock ownership, and timely ACKs on both Unix systems. Cover a blocking log sink and an inherited endpoint that fails ownership or format verification.
- [ ] 2.4 Restore the previous verified image once on a handled early startup failure, and identify the verified old image for deliberate restart after unhandled failure. Test an OS exec error, candidate crash, hung candidate, fallback success and failure, and release of the superseded image after confirmed readiness. Document the status and recovery outputs in the existing platform service guides.

## 3. Reconcile and confirm delivery

- [ ] 3.1 Connect a fresh Worker generation and publish observations before opening input. Test continued intake while the Server is unavailable, reconnect from the saved provider endpoint, and a window which changes identity during replacement.
- [ ] 3.2 Reuse direct delivery's unresolved-outcome contract without adding an updater retry rule. Test two real Codex submissions losing their replies, the same IDs/reference across restart, no duplicate input, and unrelated windows making progress while either case is still unknown.
- [ ] 3.3 Confirm or leave activation pending using the current manager identity, local intake and fresh admission state. Test a lost installer reply, repeated install, and retained logs and build records.

## 4. Accept the combined behavior

- [ ] 4.1 Record matched measurements and fault runs on macOS and Linux using the thresholds in design.md, including steady and peak Worker memory, local Receipt interval and end-to-end Message, Task and Report latency. Document failures and unexecuted scenarios as evidence.
- [ ] 4.2 Record the removed parent-child and Receipt relay code and actual additions for both stages and verify net production code decreases with all accepted scenarios retained.
