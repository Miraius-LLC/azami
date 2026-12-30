# 0017 — Verify Codex and Antigravity Member conversations

**Status** Accepted. Owned Codex seating is implemented, with rollout and
release qualification tracked in the [roadmap](../roadmap/v0-0-3.md).
Antigravity Member support is [in progress for v0.0.3](../roadmap/v0-0-3.md#remaining-release-work).

## Context

A provider TUI can replace its current conversation without changing the
pane or process. A hook emitted on the next prompt does not invalidate the
old seat in time. A thread listed by an App Server does not prove which
conversation a separate terminal UI is using.

## Decision

On every OS, Codex Member work requires an Azami-owned conversation.
A foreground client owns one Codex App Server child, one stdio connection
and one conversation. The CLI presents the interaction in its terminal.
A host plugin such as Herdr can present the same conversation without
owning it. See [ADR 0018](0018-keep-azami-independent-of-host-plugins.md).
The Worker publishes verified launch evidence for seating.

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

### Antigravity shared receivers

An ordinary `agy` terminal can be a Member. With consent, setup writes
an absent `sharedServer` setting as `auto-start` and offers a minimal
status callback if the user has no status line. Existing values stay in
place. Removal undoes only the unchanged values setup can identify as
its own. The user owns the shared server and receiver lifecycle.
`azami agent create agy` is an optional launch entry to the same route.

1. Verify the same-user foreground window and receiver process generation.
2. Verify the shared server generation and the receiver's live connection
   to it. An embedded receiver cannot satisfy this check.
3. Verify the current conversation from the receiver's status callback.
   SessionStart and PreInvocation can contribute when their origin is
   verified against that receiver. Ambiguous evidence leaves the work
   recorded and waiting.
4. Use one eligibility decision for the CLI and Herdr Picker. Show
   embedded or unverified windows with the reason and how to reopen the
   same conversation. Recheck following loss or replacement.
5. Verify the placement, offer, window, generations, live attachment and
   conversation just before starting an isolated notice sender. Send
   only a reference and fixed read instruction in the startup prompt.
   Send no terminal keys. The Member reads the body through existing
   commands.
6. Tie the notice input and invocation evidence to the original Delivery
   before confirming start. A queued notice does not establish start,
   and a started notice does not prove the body was read. Reconcile
   any possibly submitted notice without replay or redirection.

The provider offers no atomic window check and submission. If the user
switches in that gap, the notice can enter the pinned old conversation.
Reconcile the recorded outcome and surface a verified mismatch using
existing delivery feedback. Never treat old placement evidence as
authority to read the body. The shared terminal route preserves the
user's existing screen and session, which a separate owned ACP client
would replace with a different interaction. Inline Codex and Claude
delivery continues through its existing routes.

## Consequences

Independently launched Codex TUIs continue to support ordinary Codex work.
After the stock-seat cutover they no longer provide Member reads, writes or
automatic Delivery. The development deployment keeps existing stock seats
active while the owned workflow qualifies. Preserve
eligible native routes on mixed Nodes and reconcile valid Receipts against
their original admissions under [ADR 0004](0004-delivery-and-state.md).
See the [OpenSpec design](../../openspec/changes/archive/2026-12-27-own-member-sessions/design.md)
and the [release roadmap](../roadmap/v0-0-3.md) for rollout and qualification.
