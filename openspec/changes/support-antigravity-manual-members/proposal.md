## Why

Antigravity CLI users can read Azami's bundled role guides now. Completing a Task as a seated Member also requires Azami to verify which conversation is active in the calling pane before it releases Team work or records a Report.

## What Changes

- Qualify the macOS standalone Antigravity CLI TUI before enabling a manual Member seat. A conversation switch must invalidate the previous seat before the first prompt in the new conversation.
- Support listing and reading Tasks and submitting Reports through the existing seated CLI. Manual Message reads and writes for Antigravity are outside this phase. The coordinator uses the existing seating, assignment, and Report workflow.
- Keep automatic Delivery unavailable for the Antigravity Member while preserving Claude Code and Codex Task and Message Delivery on the same Node.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `member-identity`: Require current, pane-bound Antigravity conversation evidence for manual Member operations.
- `message-delivery`: Exclude manual-only Antigravity targets before input authorization and keep other targets eligible.

## Impact

The work affects provider observation, the runtime catalog, and Worker route selection. It reuses the existing Member credential exchange and seated commands. It adds no Server RPC, Ledger migration, provider credential, or automatic Delivery route. A live qualification gate precedes implementation.
