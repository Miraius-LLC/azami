## Why

A delivery capability change can make a prepared seating change reject the same Member in the same conversation.

## What Changes

- Identify the seated caller by the conversation and its current placement.
- For seating changes, compare the caller's window, launch, conversation, and Worker generation with the evidence from Prepare. Delivery capabilities and the inventory revision do not enter this comparison.
- Preserve the existing ability of recoverable Message and Task operations to finish across a Worker reconnect in the same conversation.

## Capabilities

### Modified Capabilities

- `formation-command-entry`: Verify caller continuity for seating changes and recoverable commands.

## Impact

Server-side Formation entry. Seating targets still use their existing eligibility checks.
