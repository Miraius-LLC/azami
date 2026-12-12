+++
date = "2026-12-12"
area = "Checks"
title = "Avoid releasing test ports before the listener is ready"
status = "On hold"
experiment = "Inspect integration fixture startup for sockets opened to choose a port, then dropped before another bind."
result = "Dropping the socket allows another process to claim the same address. No product failure was reproduced. The restart fixture already tests retained listeners."
reason = "Inventory the remaining fixture starts, then reuse retained listeners where an extra bind affects the case under test."
+++

The [CLI smoke fixtures](../../../apps/azami/tests/cli_smoke.rs)
include tests that retain both listeners across server restarts and
assert that a second bind fails while the addresses are reserved. They
also include cases that use an ephemeral port number for configuration
validation. Preserve tests that deliberately exercise a failed bind.

For a path that needs a live listener on the chosen address, keep the
bound socket open and pass it into the fixture server where possible.
Use a shared startup helper only when it preserves each test's failure
boundary. Demonstrate the race with a deliberate competing bind and
confirm the same fixture assertions still run on SQLite and PostgreSQL.
The proposal has no measured suite-wide reliability or timing impact.
