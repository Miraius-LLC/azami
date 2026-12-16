# Tasks

## 1. Establish provider evidence

- [x] 1.1 Compare default and explicit socket startup on macOS with Claude Code 2.1.348. Record foreground PID, hook, PID registration and socket inode for fork, same-process clear and same-process resume. Try stale and current UUID inputs, including a fork with no provider ID and no forwarded hint. Record the limits of the samples.
- [x] 1.2 Reuse the foreground resolver for Worker observation, native input and CLI selection. Reread the registry before publishing and preserve the last native-input check.
- [x] 1.3 Test a matching A through temporary socket loss for ordinary reads and writes, and ensure conflicting evidence never revives stale A or authorizes seating or native input.
- [ ] 1.4 Verify the kernel peer and foreground generation checks through the real Worker on each supported OS. Exercise delayed visibility for a real foreground fork by controlling the observation order, using the measured same-process resume lag as a separate control.

## 2. Verify observation

- [x] 2.1 Install and remove Claude SessionStart beside the existing hook. Preserve user hooks, Codex handling and Receipt settlement.
- [ ] 2.2 Exercise an unlabelled, still-open foreground fork with no notification and with delayed registry visibility. Verify the Worker picker reaches B and the CLI selects B without a full pane scan on each tick.
- [ ] 2.3 Test a background or wrong-pane report, a duplicate, a replaced PID, unchanged A on compact, and missing native evidence for B. Verify the diagnostic directs users to the current native delivery setup.
- [x] 2.4 In the same foreground generation, switch A to B and back to A. Deliver the late B hint and omit A's hint. Verify fresh foreground, registration and peer evidence restores A.

## 3. Verify delivery recovery before declaring it available

- [ ] 3.1 Separately verify coordinator-authorized Member rebind and owning-Operator coordinator recovery when those changes are available. Check one eligible Delivery and its Receipt in each flow.
- [ ] 3.2 Confirm that an A offer or pinned CLI call cannot follow B, an expired Message notice remains expired, and an unknown input outcome stays out of automatic resend.
- [x] 3.3 Document the distinction between observing B and restoring delivery through the appropriate placement recovery path.
- [x] 3.4 On macOS, switch after route selection and immediately before native input. Verify zero input at the destination before enabling publication. Reject a previously issued picker reference at the final seating check after the observation becomes continuity-only.
