## Decision

Use the replayed Task and Delivery state in the retirement audit. A closed Task makes its ordinary reservation obsolete when there is no unresolved input. Cancellation notices have their own lifecycle and remain subject to the existing audit. Keep the shared pending and reoffer predicates, the ledger writer fence and the required Event gate.

`CloseTask` rejects unresolved input, so the retirement audit checks for it again as a defensive measure.
