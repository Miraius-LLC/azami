## Why

Prepared commands can reject a Member whose delivery capabilities changed or whose adapter briefly could not read the calling conversation.

## What Changes

- Compare the caller's window, launch, conversation, and Worker generation across Formation preparation and execution.
- Accept an unreadable post-Prepare adapter observation only with current Worker evidence for the original caller.

## Capabilities

### Modified Capabilities

- `formation-command-entry`: Keep the verified caller fixed across preparation and execution.

## Impact

Formation entry and local terminal evidence. Existing CLI diagnostics and delivery authorization remain in use.
