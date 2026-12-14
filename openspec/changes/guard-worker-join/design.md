# Design

Check the saved Worker origin, the effective configured Worker origin,
and the requested origin's credential before reading a pairing input.
Serialize local join and recover operations so one cannot change the
enrollment under another's confirmation.

When an enrollment exists, use its stored Worker credential to request
the old Node ID and the Team IDs and seat counts for that Node from a
read-only ledger snapshot. Count current occupants even when their pane
observations are stale. The Server derives the Node from the authenticated
credential. The response contains no pane/session IDs, Task contents, or
information about seats on other Nodes.

An older or unreachable Server leaves the impact unknown. Both an
unknown impact and a verified empty seat list still require authorization
to replace an existing enrollment. This also covers seats added after
the check. An affirmative terminal answer or `--replace` authorizes the
existing enrollment flow. Stdin and stderr must both be terminals for
confirmation, and JSON never prompts. Stop before consuming pairing input
on a refusal. Successful replacement reports Operator revocation guidance.
The Operator handles Task and seat cleanup before revocation. Join does
not revoke the old Node, move seats, or alter the running Worker.
