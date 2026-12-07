+++
date = "2026-12-07"
area = "Dependency"
title = "Metrics facade crate"
status = "Declined"
experiment = "Approach considered: replace typed metric label sets with a string-label facade at `docs/architecture/metrics.md:12`."
result = "Performance: not measured."
reason = "String labels weaken the typed label contract. Revisit if a facade enforces finite typed labels."
+++
