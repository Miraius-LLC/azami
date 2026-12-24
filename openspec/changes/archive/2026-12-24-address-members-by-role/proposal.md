## Why

Members know one another by Role. Sending a private Message currently requires looking up a Member ID and loses the window label in the scoped recipient list.

## What Changes

- Accept the exact Role ID in the existing same-Team Message recipient field.
- Accept the same selector in Coordinator Task creation and Member show.
- Show the Role and verified window label alongside recipient Member IDs.

## Capabilities

### New Capabilities

- `message-recipient-selection`: Resolve a private Message destination within the sender's Team and list the available recipients.

## Impact

Message preparation, the Member recipient list, the additive read response, CLI help, and English and Japanese output. No migration is required.
