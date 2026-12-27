# Proposal

## Why

Agent handoffs and recovery commands repeatedly carry full object IDs and Team selectors. A routine Message notice can use `azami message read 1a2b3c4d` when the recipient's verified seat supplies the Team. Task commands, help, and recovery output also have removable characters.

## What Changes

- Accept unprefixed eight-digit hexadecimal references for Messages, recorded Message sends, and generated Task IDs only when unique across the retained Ledger. Preserve exact full IDs and define the collision recovery paths.
- Shorten routine Message notices and Task Delivery commands when the destination window has a unique Team. Keep canonical identities in JSON. Keep notice addresses and the handoff marker short, with repeated guidance in the Agent skills.
- Use the verified seat for ordinary source Team selection. Keep explicit immutable targets for saved destinations, irreversible operations, and recovery commands that must stay in the original scope.
- Use shorter syntax for frequently repeated options and a positional Member recipient for Message writes. Preserve full Command IDs, their input safety, and cursor semantics.

## Capabilities

### New Capabilities

- `short-cli-references` governs typed short references, ambiguity, and their use in agent-facing commands.

### Modified Capabilities

None. The new capability adds shorthand while preserving the authorization, identity, and recovery rules of the existing commands.

## Impact

CLI argument parsing and output, shared Formation entry, authorized Message and Task reads, Worker notification rendering, localized help and skills, and storage lookups in SQLite and PostgreSQL. Stored identities, event versions, receipt correlation, and Command ID semantics stay the same.
