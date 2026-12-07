+++
date = "2026-12-07"
area = "Dependency"
title = "anyhow"
status = "Declined"
experiment = "Approach considered: use a general wrapper for domain and CLI errors at the typed error boundary described under Agent-first interface in `docs/conventions/cli.md`."
result = "Performance: not measured."
reason = "Erasing the concrete error type would obscure the mapping from failures to codes and exit statuses. Revisit if a wrapper preserves typed classification end to end."
+++
