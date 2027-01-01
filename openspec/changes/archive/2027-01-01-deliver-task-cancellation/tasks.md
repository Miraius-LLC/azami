## Cancellation and its notice

- [x] On the installed candidate, use `azami task cancel` with a replacement Task and a reused window. Verify one notice to the original conversation, its own Receipt, zero input to the reused conversation, and no forced tool stop. Record the supported waiting states and limitations.

The [ordinary-terminal experiment](../../../../docs/experiments/worker/cancellation-notice-pty.md) and [acceptance inventory](../../../../docs/reviews/v0-0-3-acceptance-evidence.md#remaining-rows-for-v003) record the route trials and both-Ledger cancellation evidence. The `task/cancel` scene covers the CLI cancellation and canceled status. The [installed cancellation check](../../../../docs/reviews/v0-0-3-acceptance-evidence.md#installed-task-cancellation) records the everyday build's behavior and limits.
