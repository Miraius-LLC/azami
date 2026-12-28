## Context

A qualified observation can already identify the process and conversation that own a Claude window. A separate foreground recheck currently requires exactly one process in the entire foreground list.

## Decisions

Use the qualified PID to resolve one eligible foreground entry. Keep the existing foreground group, generation, conversation, stopped-job, and current-window checks. Avoid changing the dedicated Codex route or the proof that a shell is empty.
