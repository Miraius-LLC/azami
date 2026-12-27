# Tasks

> Consolidated into [rebind-member-session](../../rebind-member-session/tasks.md) on 2026-12-28.

## 1. Establish provider evidence

- [x] 1.1 Compare default and explicit socket startup on macOS with Claude Code 2.1.348. Record foreground PID, hook, PID registration and socket inode for fork, same-process clear and same-process resume. Try stale and current UUID inputs, including a fork with no provider ID and no forwarded hint. Record the limits of the samples.
- [x] 1.2 Reuse the foreground resolver for Worker observation, native input and CLI selection. Reread the registry before publishing and preserve the last native-input check.
- [x] 1.3 Test a matching A through temporary socket loss for ordinary reads and writes, and ensure conflicting evidence never revives stale A or authorizes seating or native input.
- [ ] 1.4 Verify the kernel peer and foreground generation checks through the real Worker on each supported OS. Exercise delayed visibility for a real foreground fork by controlling the observation order, using the measured same-process resume lag as a separate control.

## 2. Verify observation

- [x] 2.1 Keep the existing hook installation. Verify Receipt evidence without the input socket or a scan of other panes.
- [ ] 2.2 Exercise an unlabelled, still-open foreground fork with no notification and with delayed registry visibility. Verify the Worker picker reaches B and the CLI selects B without a full pane scan on each tick.
- [ ] 2.3 Exercise background and replaced processes in an isolated Worker trial. Verify the missing native evidence diagnostic.
- [x] 2.4 In the same foreground generation, switch A to B and back to A. Verify independent evidence restores A without any lifecycle hints.
- [x] 2.5 Verify that a shared snapshot and reconciliation deadline preserves completed evidence and that known panes skipped by the deadline get a turn.
- [x] 2.6 Verify that interruption of the final known pane by the shared deadline gives it the first turn on the next refresh.
- [x] 2.7 Verify that an interrupted pane yields to the next pane when the next refresh also runs out of time during its check.

## 3. Verify delivery recovery before declaring it available

- [ ] 3.1 Separately verify coordinator-authorized Member rebind and owning-Operator coordinator recovery when those changes are available. Check one eligible Delivery and its Receipt in each flow.
- [ ] 3.2 Confirm that an A offer or pinned CLI call cannot follow B, an expired Message notice remains expired, and an unknown input outcome stays out of automatic resend.
- [x] 3.3 Document the distinction between observing B and restoring delivery through the appropriate placement recovery path.
- [x] 3.4 On macOS, switch after route selection and immediately before native input. Confirm the guarded path sends zero bytes when its resolver observes B. Treat the real delayed-registration trial as a separate publication gate. Reject a previously issued picker reference at the final seating check after the observation becomes continuity-only.
- [x] 3.5 Exercise delayed registration with a real macOS Worker and Claude in disposable settings. Confirm zero accepted user inputs and zero Receipts for the old UUID. Check a positive control on the same route.
- [x] 3.6 Verify that a transient observation loss at BeginInput defers without admission and recovers on the same generation. Preserve the retirement reservation and input fences.
- [x] 3.7 Verify that a real offer deferred at BeginInput for retirement maintenance recovers once after release on the same Worker generation.
- [x] 3.8 Drop a Message notice's observation after Bind, restore it after the definitive refusal, and verify one admission, input and Receipt on the same Worker generation.
- [x] 3.9 Verify that a bound Message notice waits through a definitive retirement-pause refusal and resumes after release with one input and Receipt, and that closing the input gate stops an outstanding retry wait.
