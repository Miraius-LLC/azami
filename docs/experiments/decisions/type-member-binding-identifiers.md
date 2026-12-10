+++
date = "2026-12-10"
area = "Server"
title = "Use typed identifiers in Member bindings"
status = "On hold"
experiment = "Consider retaining RunId, MemberId, and SeatBinding in the server's MemberBinding and converting at the protocol boundary."
result = "Reviewed by static inspection. No implementation or performance measurement."
reason = "Revisit during pre-release cleanup. The existing credential flow already works, and this change primarily reduces the chance of mixing identifiers."
+++

The current server binding stores its Run, Member, Node, pane, and session
identifiers as strings. A later change should preserve the semantics of
credential scope and rejection, including a seat change between snapshot
and credential exchange. The protocol representation should remain stable.
