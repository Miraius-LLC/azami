# Design

## Context

The fresh interactive launch and an explicitly resumed launch can use the
same dedicated App Server boundary. The Worker publishes a conversation
after qualifying the launch and its listener.

## Decisions

- Reuse the dedicated launcher for a fresh interactive launch on macOS and
  Linux. Codex owns the terminal interface and approvals. Azami's seated
  CLI handles Tasks and Reports.
- Resolve a registered terminal adapter at launch. The Worker can later
  verify the matching terminal and listener even if it started after Codex.
- Keep App Server diagnostics in the private launch directory. Restore the
  terminal before reporting a failure and retain a diagnostic path only
  when the diagnostic was saved with owner-only access.
