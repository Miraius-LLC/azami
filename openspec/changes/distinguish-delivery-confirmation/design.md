# Design

Use the existing Worker outcome flag and live offer to distinguish ongoing
read-only reconciliation from a final unknown result. Keep recording that
uncertainty to prevent another input, and use the existing outcome reason
to preserve the pending stage during a short disconnection. The final report
or the existing expiry sweep can register the same idempotent sender notice.
After the recipient Worker's connection lease lapses, the existing
maintenance tick settles unresolved direct offers, including claims whose
first outcome never arrived. Codex queue acceptance is evidence of admission and
does not by itself trigger a disconnect notice. The read probe skips the
Ledger writer when there is no candidate. A write checks the current lease
again, settles the outcome, and relies on the existing notice ID to deduplicate
the notification. At body expiry the same notice also covers unoffered
announcement recipients.
During replacement, an older Server may notify early and an older CLI may display confirmation pending as unknown.

Derive the Task's confirmation state from its input admission, Receipt, and
recorded expiry. Keep the current-assignment Report guidance.
