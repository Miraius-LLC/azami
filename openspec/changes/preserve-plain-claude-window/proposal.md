## Why

One incomplete observation can remove a live ordinary-terminal window and
misreport a missing sender seat as a missing Team name.

## What Changes

- Publish the same Claude window as pending when the same terminal and
  process remain independently verifiable but the conversation cannot be
  confirmed.
- Report a missing source seat before filtering by the source Team name.

## Capabilities

### Modified Capabilities

- `member-identity`: Preserve a pending terminal without a live binding.
- `message-delivery`: Distinguish a missing source seat from a Team name mismatch.

## Impact

The Worker publishes window continuity separately from a verified route.
Message preparation classifies the source from its existing Ledger read.
