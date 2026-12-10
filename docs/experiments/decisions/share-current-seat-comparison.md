+++
date = "2026-12-10"
area = "Formation"
title = "Share the current seat comparison"
status = "On hold"
experiment = "Consider sharing the pure occupant and binding comparisons used by application authorization and ledger writes."
result = "Reviewed by static inspection. No implementation or performance measurement."
reason = "Revisit during pre-release cleanup. The expected gain is a smaller set of duplicated comparisons, and preserving the distinct authorization and replay outcomes requires focused tests."
+++

Each caller owns its Role lookup and error ordering. Ledger writes retain
their session check and compare against the current binding inside the
transaction. A caller that only has a Member and Role can share the
occupant check alone.
