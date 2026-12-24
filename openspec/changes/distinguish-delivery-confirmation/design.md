# Design

Use the existing Worker outcome flag and live offer to distinguish ongoing
read-only reconciliation from a final unknown result. Keep recording that
uncertainty to prevent another input, and use the existing outcome reason
to preserve the pending stage during a short disconnection. The final report
or the existing expiry sweep can register the same idempotent sender notice.
The existing maintenance tick also settles pending checks after the recipient
Worker's connection lease lapses. A renewed connection keeps the check live.
During replacement, an older Server may notify early and an older CLI may display confirmation pending as unknown.

Derive the Task's confirmation state from its input admission, Receipt, and
recorded expiry. Keep the current-assignment Report guidance.
