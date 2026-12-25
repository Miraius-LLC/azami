# Proposal

## Why

A coordinator can seat a fresh Azami-owned Codex conversation before its
first prompt, but today someone still has to ask it to check for Tasks.
Deliver Tasks to that conversation before retiring stock Codex seats so
the migration preserves automatic work intake. A seated owned conversation
also needs Messages during an active turn. Today the owner exchanges Task
requests, while direct Messages have no route to its private provider stream.

## What Changes

- Make a newly seated, connected and idle owned Codex pane eligible for
  automatic Task Delivery before anyone has typed a prompt.
- Let the foreground owner order automatic input with local editing,
  turns, approvals and withdrawal. A busy pane keeps its draft and its
  ongoing interaction.
- Reuse each Delivery's admission, Receipt and recovery lifecycle. Keep
  ambiguous submission outcomes visible without repeating input.
- Stage A qualifies automatic Task Delivery while preserving stock
  Codex, manual work and qualified routes on mixed Nodes. Stage B qualifies
  ordinary Messages to idle and working owned windows on Linux, macOS and
  Windows for v0.0.3. The same-Task workflow, cancellation notices and
  restart recovery retain their separate qualification.
- Land stock rejection after both stages pass and the approved
  coordinator migration qualifies. Use explicit typing mode with OS
  line editing in the installed client. Keep the first Delivery fixture
  in a dedicated automatic pane.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `message-delivery`: Deliver a Task through its verified owned Codex
  connection, with correlated turn-start evidence and bounded recovery.
  Deliver ordinary Messages over the same owner channel, with evidence
  from the exact conversation and, for steering, the original active turn.

## Impact

Use the existing owner, Worker, Server and Ledger. Add only the typed
route, evidence and capability needed to distinguish it from hook-based
Delivery. No new network RPC, daemon or queue is planned.
