# Proposal

## Why

A new Codex pane can have a live thread before Herdr has a session to seat or
the standalone queue can accept a Task. A verified connection to that thread
lets Azami deliver the first real Task while leaving the terminal input field
in the user's hands.

## What Changes

- Offer an opt-in launch for a fresh local Codex pane. Keep the stock Codex
  TUI and attach it to one private App Server for that pane. Reuse a Herdr
  launch path that can prove the attachment before the first turn.
- Seat the blank pane through the existing Formation flow. Deliver its
  first Task once through the native queue and verify the existing hook
  Receipt and a subsequent seated command.
- Make Compact an optional follow-up for an explicit coordinator request
  against the closed Task's current assignee. Enable it only with proven
  arbitration against human-started turns. Report Task close and Compact
  separately.
- Defer existing-pane takeover, Claude SDK launch, automatic recovery,
  automatic Compact, and other slash commands. Limit the support claim to
  Herdr until another terminal passes the same seating and Receipt checks.

## Capabilities

### New Capabilities

- `codex-pane-sessions` — verifies a fresh Codex pane's live App Server binding
  for seating and native Delivery, with a conditional typed Compact action.

### Modified Capabilities

None. The opt-in path uses the current seating, Delivery, and Receipt contracts.

## Impact

The local launcher or Herdr integration supplies verified pane and thread
evidence. The Worker uses that evidence at its existing observation and native
Delivery boundary. The stock TUI, standard enrollment, and Formation commands
remain available. Initial seating and first delivery reuse the existing
Server protocol and ledger records. Conditional Compact needs a separate
implementation decision for recording and exposing its outcome.
