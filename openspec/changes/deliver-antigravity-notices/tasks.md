## 1. Qualify the ordinary provider route

- [x] 1.1 Exercise temporary auto-start, second-window attachment, first-window exit, daemon loss, approval, drafts, and the first displayed notice after resume without writing receiver keys. Confirm that fresh windows with no conversation cause no sender to start.
- [x] 1.2 Qualify the current-conversation callback while an attached receiver switches between idle conversations.

## 2. Discover and seat the receiver

- [x] 2.1 Exercise consent, existing settings and removal ownership for shared server and callback setup.
- [ ] 2.2 Parse receiver-side observations and verify the current same-user window, both process generations and live attachment. Cover missing or replaced evidence.
- [ ] 2.3 List ordinary windows and use the shared eligibility decision from both the Picker and CLI. Exercise pending conversation attachment and embedded-window guidance.
- [x] 2.4 Verify that an optional silent title callback preserves a custom status line and only removes its own unchanged setting.

## 3. Deliver and recover

- [ ] 3.1 Reopen a detached receiver and submit the original waiting Message notice once. Exercise approval, drafts and sender exit.
- [ ] 3.2 Measure the hook result size, timing, invocation order and coexistence with user hooks. Preserve existing read guidance for an oversized body.
- [ ] 3.3 Return the original Message, Task or Report body once for the exact first invocation and verify the matching conversation history before recording a Receipt.
- [ ] 3.4 Verify restart, switch and lost-result reconciliation, including replay of a saved start without another hook, zero sends on unknown evidence, and no replay after possible submission.
- [ ] 3.5 Run installed-provider scenarios and count started notice turns, matching injected bodies and inconclusive trials. Run the related Codex and Claude scenes.
