## Context

The Task and initial Delivery facts commit before the Worker queue check.
A later failure cannot undo that transaction. Both entry paths use the same
Task write and response code.

## Decisions

Return success with the Task ID after a confirmed write or matching replay.
Describe what the reply can establish: queued for a live Worker, a deferral
recorded with a reason, or no delivery confirmation. A queued offer is
not a Receipt. An absent field from an earlier Server or an authorized
reconciliation without current Delivery evidence is unconfirmed. A deferral
in a replayed creation records what happened at that write. Current status
may have advanced. Use additive enums and retain the existing Task ID
field. Keep the pre-commit failure path and Client retry policy unchanged.

Report the matching Task ID when the same authorized Command ID and intent
are reconciled. Existing fenced recovery may reoffer eligible work. It
does not create another Task or bypass input admission. Avoid additional
database reads just to render the reply.

If retry reservation fails, roll back that transaction and retain the
earlier committed Task. If the new reservation's commit acknowledgement
is lost, report it as unconfirmed and send no offer from the request.
The first creation still requires a confirmed write.
