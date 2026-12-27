## Context

Antigravity CLI supplies a conversation ID to its status line and title.
Herdr's Antigravity integration learns an ID from `PreInvocation`.
Those are reports from an independently controlled terminal. They do not
establish ordering between a conversation switch and Member authorization.
An unsigned-in trial reached sign-in and did not qualify either callback.
[Google status line](https://antigravity.google/docs/cli/statusline/) ·
[Herdr integration](https://herdr.dev/tui/docs/integrations/#antigravity-cli)

## Decisions

Use the existing provider's `agy acp` child over stdio with ACP v1. The
shared foreground client opens one session with `session/new` and accepts
the returned `sessionId` before the first prompt. Use a dedicated native
Herdr pane on macOS, and keep the provider's permission and authentication
flows. Qualify launch-scoped tools, response streaming, explicit approval
and denial, cancellation and cleanup. Refuse a mode that cannot supply the
required evidence. [Google Antigravity ACP](https://antigravity.google/docs/cli/acp/) ·
[Common design](../archive/2026-12-27-own-member-sessions/design.md)

Use the shared generation, live-owner check and picker to seat that
conversation. A standalone Antigravity TUI remains eligible for ordinary
user work and role guides. Neither its cached conversation ID nor a late
callback supplies Member authority. The only exposed Member operations
are Task list and Result. Complete the shared disconnect and Ledger
admission checks in addition to the macOS Antigravity walkthrough.

Apply the shared per-target manual Delivery policy. Do not disable
eligible Claude Code Delivery on a mixed Node. Qualify Antigravity
seating and Task completion before v0.0.3 under
[ADR 0017](../../../../docs/adr/0017-own-member-sessions.md).

## Risks / Trade-offs

The official provider must support session-scoped tools and cancellation
in the installed version. Qualification precedes implementation. Keep
headless and standalone TUI observation outside this change. The shared
design counts **6–10 files** for the Antigravity-specific work.
