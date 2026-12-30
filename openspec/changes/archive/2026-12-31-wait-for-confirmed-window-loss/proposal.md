## Why

A delayed terminal inventory can currently withdraw observations of working Members. A partial report can then trigger window-loss notices and obscure the actual state of their work.

## What Changes

- Mark windows without fresh evidence as unverified while the terminal inventory is unavailable.
- Keep input and seating disabled for these windows and retain the existing limited continuity evidence.
- Use the next successful inventory to resume ordinary recovery or to confirm an absent window.

## Capabilities

### Modified Capabilities

- `member-turn-end-notice`: A terminal inventory timeout does not establish a window loss.

## Impact

The terminal adapter changes how it reports an unavailable inventory. Existing clients and the Ledger keep the same formats.
