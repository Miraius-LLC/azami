# Tasks

## 1. Verify the provider evidence

- [ ] 1.1 In a disposable foreground fork, verify the new ID in the PID registry and live native socket on supported platforms. Include a background continuation and process replacement as controls.
- [ ] 1.2 Share the verified foreground resolver across observation, native routing and the CLI's selected target. Preserve the canonical ID and pinned retry binding.

## 2. Wire the local hook

- [ ] 2.1 Add and remove the Claude SessionStart handler using the existing hook settings editor. Preserve user settings, the Codex path and the existing Receipt handler.
- [ ] 2.2 Dispatch bounded lifecycle hints at the existing Worker listener. Wake the current observation subscription through the unmanaged or managed path. Verify that a lost hint, Worker replacement and late registry update converge using the existing refresh.
- [ ] 2.3 Test stale Herdr IDs, missing or ambiguous foreground evidence, a wrong-pane or replayed hook, and unchanged IDs on compact.

## 3. Verify placement and delivery boundaries

- [ ] 3.1 Verify that the Worker and CLI see B while the ledger placement remains on A, including a fork with the same PID. Verify the explicit recovery entry points can consume B's complete observation when those changes are available.
- [ ] 3.2 Verify that old offers and in-flight CLI calls cannot follow B, and that SessionStart records no Receipt. Confirm that genuine prompt Receipts still follow their existing path.
- [ ] 3.3 Update the integration guide with the installed hook behavior and the explicit recovery boundary.
