## Why

Stock Claude Code can change conversations while retaining its foreground PID and native socket. The current registration may still name the previous UUID when a Member command or Delivery reaches its final authorization decision.

## What Changes

- Qualify the macOS stock Claude Code path for v0.0.3. Require positive evidence of the current conversation attachment, including when transition notifications are absent.
- Retire the previous attachment generation on a verified clear or resume. Returning to the same UUID requires fresh authorization. Keep ordinary operations available after compaction when the same attachment remains verified.
- Order retirement against protected reads, Member writes and new Delivery admission at the Server. Bind actual input acceptance to the original attachment. Explain refusals and how to reverify or recover the seat.
- Keep an Azami-owned Claude conversation outside this change. If stock mode cannot meet the qualification gate, ask the maintainer to decide whether to exclude the affected mode from release support.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `member-identity`: Bind seated authority to the current conversation attachment through the final read or write decision.
- `message-delivery`: Validate the same attachment at Server admission and bind native acceptance to it.

## Impact

The change affects existing Claude hook IPC, the foreground resolver, ordered Worker observations, seated authorization, Delivery admission and provider acceptance. Use the current seat and Ledger boundaries. [ADR 0012](../../../docs/adr/0012-shared-formation-command-entry.md#conversation-attachment-authorization) records the lasting authorization rule.
