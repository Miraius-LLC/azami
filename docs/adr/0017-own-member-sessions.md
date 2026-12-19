# 0017 — Own Codex and Antigravity Member conversations

**Status** Proposed.

## Context

A provider TUI can replace its current conversation without changing the
pane or process. A hook emitted on the next prompt does not invalidate the
old seat in time. A thread listed by an App Server does not prove which
conversation a separate terminal UI is using.

## Decision

On every OS, Codex Member work requires an Azami-owned conversation.
Antigravity uses the same ownership model. A foreground client in a dedicated
Herdr pane owns one provider child, one stdio connection and one
conversation. Use Codex App Server or Antigravity ACP v1 respectively.
The client provides user input, response display, explicit permission
decisions, interruption and exit. To change conversations, end the launch
and seat a fresh one.

The Worker verifies the live local owner, then publishes the pane and an
opaque session identity that includes a nonreusable launch generation.
Use existing Worker observations, revisions, picker and Server placement.
Loss of ownership or continuity withdraws the seat. Reuse of a native ID
cannot restore an old launch. Prepare alone grants no further authority
after loss. Check again at local dispatch and result release and at Server
write admission. Reconcile an uncertain submitted Result under its
original Command ID.

Expose only Task list and Result write to the conversation at first.
Keep enrollment credentials with the Worker and retain the current
same-OS-user trust boundary in [ADR 0003](0003-protocol-transport-and-auth.md).
Reuse the existing Member authorization, RPC and Ledger shape. Herdr
presents the interaction. It does not choose the provider conversation.

## Consequences

Independently launched Codex TUIs no longer provide Member reads, writes
or automatic Delivery. Existing conversations remain available for ordinary
Codex work. Migrate by reconciling outstanding sends, launching a dedicated
owned pane and explicitly seating it. The first proposed release path is
manual. An owned automatic route needs separate assurance for input
admission, replay and Receipts under [ADR 0004](0004-delivery-and-state.md).
Keep eligible native routes available on mixed Nodes.

v0.0.3 requires accepted Member workflows for Windows Codex, macOS Codex
and macOS Antigravity. Apply [ADR 0016](0016-native-windows-worker.md) for
Windows enrollment, local logon verification and packaging. Existing
managed process ownership in [ADR 0015](0015-own-managed-agent-processes.md)
continues to govern its own lifecycle. See the
[implementation design](../../openspec/changes/own-member-sessions/design.md)
for the release alternatives and scoped acceptance.
