# Deliver notices to Antigravity Members

## Why

People who open Antigravity normally should be able to seat that terminal
and receive work in its current conversation. Sending terminal keys can
answer an approval dialog, and submitting to an embedded session's saved
conversation can start an invisible turn.

## What Changes

- Offer the shared server and an optional conversation callback through setup.
  Preserve existing settings and keep the receiving terminal user-owned.
- List ordinary Antigravity windows and make verified shared windows
  eligible for both CLI and Herdr Picker seating.
- Deliver a short localized reference through the shared server. The
  first matching invocation can receive the work once through the provider's
  hook response. Record the Receipt after observing the body in the conversation.
- Tie handoff and start evidence to the original delivery. Withhold notices
  when the current recipient cannot be verified.

## Capabilities

### New Capabilities

- `antigravity-notices` defines setup, seating and reference-only delivery
  for ordinary Antigravity terminals.

### Modified Capabilities

None.

## Impact

Changes local setup, runtime classification, Worker observation and
delivery, and the Picker. Reuses the existing command, placement and Receipt
contracts and Ledger schema. Codex and Claude retain inline delivery.
