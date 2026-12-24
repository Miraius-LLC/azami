# Design

Use the existing Worker outcome flag and live offer to distinguish ongoing
read-only reconciliation from a final unknown result. Keep recording the
same durable uncertainty to prevent another input. The final report or the
existing expiry sweep can register the same idempotent sender notice.

Derive the Task's confirmation state from its input admission, Receipt, and
recorded expiry. Keep the current-assignment Report guidance.
