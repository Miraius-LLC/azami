# 0017 — Own Codex and Antigravity Member conversations

**Status** Accepted. Owned Codex seating is implemented, with rollout and
release qualification tracked in the [roadmap](../roadmap/v0-0-3.md).
Antigravity Member support is a [candidate for the next release](../roadmap/v0-0-3.md#later-releases).

## Context

A provider TUI can replace its current conversation without changing the
pane or process. A hook emitted on the next prompt does not invalidate the
old seat in time. A thread listed by an App Server does not prove which
conversation a separate terminal UI is using.

## Decision

On every OS, Codex Member work requires an Azami-owned conversation.
Antigravity uses the same ownership model. A foreground client owns one
provider child, one stdio connection and one conversation. Use Codex App
Server or Antigravity ACP v1 respectively. The CLI presents the interaction
in the terminal where it was launched. A host plugin such as Herdr can
present the same conversation without owning it. See
[ADR 0018](0018-keep-azami-independent-of-host-plugins.md). The Worker
publishes verified launch evidence for seating.

Use a nonreusable launch generation in the opaque seat identity. The Server
requires positive current ownership evidence and retains control of
placement. Share one final authorization boundary for attachment
withdrawal, protected response release and Result commit. Reconcile an
uncertain submitted Result by the original Command ID.

Scope the local tools to one authorized placement. Keep enrollment
credentials with the Worker and retain the current same-OS-user trust
boundary in [ADR 0003](0003-protocol-transport-and-auth.md).
Apply [ADR 0016](0016-native-windows-worker.md) for Windows enrollment,
local logon verification and packaging. Existing managed process
ownership in [ADR 0015](0015-own-managed-agent-processes.md) governs its
own lifecycle.

## Consequences

Independently launched Codex TUIs continue to support ordinary Codex work.
After the stock-seat cutover they no longer provide Member reads, writes or
automatic Delivery. The development deployment keeps existing stock seats
active while the owned workflow qualifies. Preserve
eligible native routes on mixed Nodes and reconcile valid Receipts against
their original admissions under [ADR 0004](0004-delivery-and-state.md).
See the [OpenSpec design](../../openspec/changes/archive/2026-12-27-own-member-sessions/design.md)
and the [release roadmap](../roadmap/v0-0-3.md) for rollout and qualification.
