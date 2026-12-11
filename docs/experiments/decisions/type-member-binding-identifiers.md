+++
date = "2026-12-10"
area = "Server"
title = "Use typed identifiers in Member bindings"
status = "On hold"
experiment = "Consider retaining RunId, MemberId, and SeatBinding in the server's MemberBinding and converting at the protocol boundary."
result = "The v0.0.2 review confirmed that MemberBinding still stores five string identifiers. No implementation or performance change."
reason = "Defer until the type change can be reviewed separately from sharing the seat comparison."
+++

The current server binding stores its Run, Member, Node, pane, and session
identifiers as strings. A later change should preserve the semantics of
credential scope and rejection, including a seat change between snapshot
and credential exchange. The protocol representation should remain stable.
See the [current seat comparison decision](./share-current-seat-comparison.md)
for the related authorization and transaction boundaries.
