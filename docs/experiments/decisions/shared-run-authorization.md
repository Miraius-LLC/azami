+++
date = "2026-12-08"
area = "Formation"
title = "Share Run authorization at the application boundary"
status = "Adopted"
experiment = "Resolve deployment bearer credentials as distinct principals and test Run operations with an Operator, a current coordinator, an assignee, and a Worker credential."
result = "The test matrix exercises restricted actions, current seating, Assignment ownership, follow-on Run ownership, and scope across Runs. Native latency: not measured."
reason = "The server already has separate credential settings, and the Run projection already records seating and Assignments. Reusing both avoids a parallel role registry or a new Operator setup step."
+++

Bearer verification preserves the identity associated with each existing
configured hash. The application checks a Member against their verified
Run and binding, and derives authority from the current Run. The ledger
keeps its existing seating checks at commit time. When integrating a new
handler, test it through the public endpoint and measure it with the shared
Run read or write latency fixture.
