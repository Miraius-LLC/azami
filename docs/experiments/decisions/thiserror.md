+++
date = "2026-12-07"
area = "Dependency"
title = "thiserror"
status = "Adopted"
experiment = "Approach: derive errors for the `TransitionError` and `ReplayError` enums in `domain/formation/src/run.rs`. See Agent-first interface in `docs/conventions/cli.md`."
result = "Performance: not measured."
reason = "Typed errors support a stable code, retry guidance, next command, and exit status. Revisit if a replacement preserves the complete typed contract."
+++
