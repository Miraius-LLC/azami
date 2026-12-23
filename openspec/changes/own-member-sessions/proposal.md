# Proposal

## Why

A terminal can keep its process and pane while changing conversations. A
hook reported on the first prompt can leave the previous Member seat usable
after that change. A private App Server also does not identify the thread
adopted by an independently running terminal UI. Azami needs a source for
the current conversation before it releases Task content or accepts a
Result.

## What Changes

- Launch a foreground Azami client in a dedicated Herdr pane. The client
  owns one provider child and one conversation. Use Codex App Server stdio
  on every supported Codex platform and Antigravity CLI ACP v1 stdio.
- Present input, responses, permission decisions, interruption and exit in
  that pane. Use existing Worker observations and revisions for the picker.
- Keep the owned MCP tools limited to Task listing and Result submission.
  Allow the existing Member Message CLI from a verified owned Codex caller
  in Herdr as well as an ordinary terminal.
- Keep the live Codex conversation through Worker replacement and
  use observed-window rebind when Codex is reopened in its verified window.
  Retire Member access and automatic Delivery for independently launched
  Codex TUIs on all platforms. Preserve eligible Claude Code routes.
- Qualify Windows Codex, macOS Codex, and macOS Antigravity before v0.0.3.
  Qualify [automatic Task Delivery to owned Codex](../deliver-tasks-to-owned-codex/tasks.md)
  and the follow-on workflow parity before retiring stock Codex seats.
  Qualify the coordinator migration and approve the retirement scope.
  Antigravity uses the manual workflow.

## Capabilities

### New Capabilities

- `owned-member-sessions` — Launch, display, seat, and authorize an
  Azami-owned Codex or Antigravity conversation for manual Task work.

### Modified Capabilities

- `member-identity` — Refuse independently launched Codex as a Member and
  reject expired owned launch identities.
- `message-delivery` — Keep retired stock Codex and manual owned targets out of
  automatic Delivery while preserving eligible targets on mixed Nodes.

## Impact

The foreground CLI, Worker provider boundary, picker, Member authorization
and Delivery route selection change. Negotiate the positive ownership
observation using the existing capability mechanism. Reuse the current
Server operations, placement and Ledger records. Windows platform qualification and packaging
remain in [the Windows change](../support-native-windows-worker/proposal.md).
Antigravity-specific qualification remains in
[the Antigravity change](../support-antigravity-manual-members/proposal.md).
