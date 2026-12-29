## Context

A qualified observation can already identify the process and conversation that own a Claude window. A separate foreground recheck currently requires exactly one process in the entire foreground list.

## Decisions

Use the qualified PID to resolve one eligible foreground entry. Reject other entries named `claude` or `codex` in Herdr's foreground list. Keep the existing foreground group, generation, conversation, stopped-job, and current-window checks.

Delivery separately qualifies the registered conversation and verifies its socket peer against the owning PID.

The dedicated Codex route and the proof that a shell is empty retain their existing checks.
