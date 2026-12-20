# Draft addendum to ADR 0004: Member status evidence

Status: adopted in [ADR 0004](../../../../docs/adr/0004-delivery-and-state.md#member-evidence-in-run-status) after design review.

## Context

Task state and report metadata are ledger facts. Window activity is an
independent Worker observation that can remain unchanged while a connection
is live. A coordinator needs both without mistaking one for the other.

## Decision

Run status may compose authorized ledger facts with volatile pane observations.
It must preserve their separate provenance. Activity, silence and receipt age
never establish Task progress, completion or stopping. Canceled work is
historical context, not open work. Inspection commands use the current caller's
authority and never substitute another credential.

An ordinary Member sees only their own detailed row and authorized reports;
the coordinator and owning Operator see their Run's seated Members. This does
not widen deployment pane inventory to reveal activity. Ended-Run exceptions
retain their existing restricted scope.

Receipt timing remains volatile and is not a new persisted Event or liveness
lease. ADR 0003 governs additive capability negotiation; ADR 0007's shared
server supplies the composed read. No new standalone ADR number is needed
because this clarifies ADR 0004's distinction between observations and state.

## Consequences

The view supports inspection, not automatic stall detection. Unknown and stale
evidence are visible; unreported window questions cannot reliably be detected.
A restart loses observations without losing ledger state. Existing databases
and baseline status readers remain compatible.
