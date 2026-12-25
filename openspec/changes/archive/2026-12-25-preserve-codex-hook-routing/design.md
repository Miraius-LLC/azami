# Design

## Ownership evidence

Use an owner-only versioned local record keyed by provider and verified
settings-file location. Bind the generated command, its placement and handler
fields to the recorded socket and Codex home. A binary hash may identify the
executable but cannot establish that Azami placed the command there. Preserve
all unrelated settings and reject ambiguity such as duplicates or modified
placement. For a pre-existing entry without evidence, use only the Stage 1
verification in `converge-local-installations` to establish the first record.
A routed mismatch remains a conflict until there is verified evidence.

## Publishing settings and evidence

Use the hook writer's lock and atomic file replacement for each file. Serialize
both providers and their ownership transaction with one per-user writer lock.
Preflight both files and save a private transition record with before/after
digests and the intended owned entry changes before publishing settings.
Revalidate bytes immediately before each publish. Publish ownership evidence
only once the settings match their recorded after state. Keep an incomplete
transition until a later invocation can classify both files as recorded before
or after, then finish only the missing verified writes. On an unexpected digest
leave both files as found and report the conflict. This does not require
automatic undo of a write that already took effect. No-op invocations skip
settings publication.

This change owns hook routing publication only. It does not add a Worker
transition or authorize reading or modifying arbitrary hook targets.
