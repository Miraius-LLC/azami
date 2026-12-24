# Design

Reuse the direct delivery retry for each live subscription and coalesce seating changes using a Ledger sequence. Reconcile tracked placement IDs while holding that subscription's dispatch gate. Only retired placements that precede the committed boundary qualify.

A direct claim requires a current seat under the Ledger writer. The Worker may still input an offer that was already issued before the commit if its withdrawal has not arrived. Restart drops the old streams. New subscriptions read the committed seats and waiting deliveries. Offer withdrawal itself needs no durable queue.

- Explicit window move keeps withdrawal before dispatch to the replacement conversation.
- Coordinator recovery keeps withdrawal ordered ahead of delivery to the recovered seat.
- Observed rebind finishes old-window cleanup before it wakes restored delivery.
- Managed restart keeps withdrawal tied to the launch outcome and replacement dispatch.
- Continuation finishes the affected Teams' withdrawals before dispatch to the destination.
- Task close and cancel do not wait on the all-Node withdrawal path.
