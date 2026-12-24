+++
date = "2026-12-09"
area = "Formation CLI"
title = "Build the Operator client with shared settings and credentials"
status = "Adopted"
experiment = "Resolve a Formation client with a test keyring and temporary protected file store. Exercise alternate origins, Worker scope, stdin precedence, and missing configuration."
result = "The CLI client setup accepts the Client credential for the effective origin, rejects other stored credentials for that invocation, and preserves the protected inputs' precedence. The server authenticates the Client and supplies the Run actor. Live keyring and latency were not measured for this change."
reason = "The CLI uses the existing endpoint, deadline, and credential resolution. The protected store owns credential selection, while server authorization owns identity and Run authority."
+++

The CLI command bindings and Worker-issued Member credentials are tracked
separately in the [Formation CLI tasks](../../../openspec/changes/archive/2026-12-24-expose-formation-cli/tasks.md).
