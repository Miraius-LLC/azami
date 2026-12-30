## Why

Stock Claude Code can switch conversations in the same process and reuse a
conversation UUID after returning to it. Existing checks cannot establish
attachment continuity through a protected operation. The maintainer chose
to preserve the daily stock Claude workflow for v0.0.3 and disclose this
limitation.

## What Changes

- Retain the existing stock Claude Code Delivery and seated authorization
  routes in v0.0.3. Document how to inspect and recover a seat and check
  outstanding Tasks after switching conversations.
- Record the Stage 1 evidence and keep attachment fencing as a follow-up
  contingent on an enforceable provider contract.
- When qualified, retire the previous attachment generation on replacement
  and order retirement against protected reads, Member writes and new input
  admission. Bind provider input acceptance to the original attachment.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `member-identity`: Document the stock seat limitation and specify the
  final attachment check for future fenced routes.
- `message-delivery`: Document stock Delivery after a conversation switch
  and specify future generation-bound provider acceptance.

## Impact

The v0.0.3 decision changes documentation. Future fencing may affect hook IPC,
foreground resolution, Worker observations, seated authorization and provider
input acceptance. [ADR 0012](../../../../docs/adr/0012-shared-formation-command-entry.md#conversation-attachment-authorization)
records the shared authorization rule for qualified routes.
