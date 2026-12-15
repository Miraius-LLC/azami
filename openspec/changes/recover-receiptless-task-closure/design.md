Keep the Operator-only `team abandon-input` transition and its existing
admission lease and grace period. A Result does not establish input outcome.
The coordinator's existing close command checks the current assignment's
Result and the same lease under the writer lock. It records abandonment
before closure in one transaction. The ledger keeps the Result and any
late Receipt, and abandonment cannot authorize a successor.

Emit a reason-coded diagnostic at cause priority through the existing Worker
output path. Include the parsed Delivery ID for session and persistence
failures and the I/O error kind when a system operation fails. Emit one
routine waiting event each time a full foreground queue pauses intake.
A failed acknowledgement after a save leaves the Receipt pending.
An absent hook creates no intake event and cannot be inferred from log
silence.
