## Context

The Ledger validates that a rebound Delivery's event envelope and payload
identify the same destination Node. The recovery scan selects registered
Deliveries by the Node in the envelope.

## Decision

Use the new placement's Node in the successor envelope. Keep the old Node
on the predecessor's deferral so the two records describe their respective
attempts. The move, deferral, and successor still commit atomically. The
existing admission and cancellation rules decide whether a successor is
created.
