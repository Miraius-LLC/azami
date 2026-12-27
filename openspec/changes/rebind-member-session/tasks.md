# Tasks

## 1. Keep the same placement and authority

- [x] Consolidate caller and placement checks at the seating writer. Exercise an observation gap, Worker replacement, Node revocation during commit, and a reused window address with a different verified identity without reviving former authority, and a lost commit response reconciled by the original Command ID.
- [x] Verify that agent exit leaves the same seat and work recorded. Reopen with fresh evidence, and verify that an unrelated launch or an unverified replacement cannot take over that seat.

## 2. Follow a verified continuation

- [x] Qualify resume and supported Claude clear paths on supported hosts before the first prompt. Verify that the same Member and Role follow a proved successor and that missing, reordered, ambiguous, or intervening conversation evidence leaves the recorded placement unchanged. Cover unavailable and ambiguous transcript evidence separately from verified absence.
- [x] Verify authorized coordinator recovery and replacement through the same writer with and without Herdr. Preserve Member, Role, and work, reject stale or foreign authority, and reconcile a lost reply by its original Command ID.

## 3. Preserve pending work through the change

- [ ] Verify on both supported Ledgers that only known unsubmitted work follows the committed placement, while accepted input, uncertain input, and late Receipts stay with their original attempt. Cover cancellation or removal racing the change, preserve delivery identity and deadlines, and ensure no second input, including a partial old input during a clear.
- [ ] Run the installed-build seat recovery cases for ordinary terminals and Herdr, including an existing conversation reopening in another window and a verified successor resuming pending work without a user prompt.

## Claude observation

- [x] In an isolated stock Claude terminal, verify foreground and registration with a missing hook, a delayed or unreadable registration, a verified in-process conversation change, and a provider still reporting the previous conversation. A live ordinary terminal remains pending while independently identifiable. Incomplete evidence grants no new authority. Once a different identity is verified, refuse new input using the superseded observation. See the [stock workflow limitation](../../../docs/seated-run-commands.md#switching-claude-code-conversations) for switches that cannot be verified. Check the matching-seat recovery and no duplicate Receipt after reconnect.
