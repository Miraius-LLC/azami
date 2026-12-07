+++
date = "2026-12-07"
area = "Dependency"
title = "prometheus-client"
status = "Adopted"
experiment = "At the time of this decision, the crate was not yet a dependency. Define label types as specified in Collection and export in `docs/architecture/metrics.md` and the Phase 1 library baseline in `docs/adr/0005-storage-and-speed.md`."
result = "The server uses prometheus-client 0.26 with typed outcome labels for readiness and ledger reachability counters on the loopback health listener. Export performance: not measured."
details = "[Available server metrics](../../architecture/metrics.md#available-server-metrics)"
reason = "Typed label sets constrain metric dimensions. Revisit if the exporter requirements change or an alternative preserves the label policy."
+++
