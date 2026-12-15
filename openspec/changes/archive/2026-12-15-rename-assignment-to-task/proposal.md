# Rename Assignment to Task

## Why

Use Task for Azami's bounded work unit and `task` for its CLI object.
The change must preserve v0.0.2 Ledger readability and interoperable wire
names while distinguishing Azami work from agent-runtime tasks.

## What Changes

- Rename domain/application vocabulary and ordinary Rust identifiers from
  Assignment to Task; update CONTEXT.md and current user-facing prose.
- **BREAKING:** Replace `assign` with `task`, with explicit `task create`,
  `task close`, `task cancel`, and `task reports`; reserve `task wait` for
  the separately implemented waiting feature. Do not retain an assign alias.
- Freeze persisted data and existing protocol names at compatibility
  boundaries; map them to Task internally without rewriting stored facts.
- **BREAKING:** Use `--task`, task-shaped CLI JSON and error codes, and
  Formation version 1 `[task_defaults]`; retain no old public aliases.
- Generate new Task IDs with `task:` while accepting all existing IDs
  unchanged, including committed retries that return old IDs.
- Label native delivery headers as `Azami Task` (Japanese: `Azami の Task`),
  preserving user-authored bodies, IDs and correlation markers.
- Land behavior-preserving preparation first, then one coherent public cutover;
  integrate C+D and organize-cli-by-noun in one candidate, then rebase identity
  and waiting work onto that base. This change owns task create/close/cancel/
  reports; organize-cli-by-noun owns the other command rearrangements.

Run start across mixed old/new toolchains is unsupported because Formation
TOML is sent verbatim. Upgrade server, Workers and CLI together; settle
unknown creation outcomes before upgrading or rolling back. No TOML
translation layer is introduced. Every intermediate develop build remains
usable; new ID generation, public Task syntax and CLI rearrangement enter
develop together in one integration candidate and ship in the same version.

## Capabilities

### New Capabilities

- `task-terminology`: Task vocabulary across user/domain surfaces with
  preserved storage/wire names and an explicit public-interface cutover.

### Modified Capabilities

None. This additive compatibility contract governs the rename; reconcile
terminology in existing Formation and pending CLI contracts in the same
implementation candidate, while preserving lifecycle behavior and declaring the public syntax breaks.

## Impact

See the single impact table in design.md for the recommended boundary.
Internal preparation preserves current behavior; the ID policy, CLI paths,
localized delivery headers, Formation parser, documentation and examples
switch together in the public cutover. Storage codecs
and protocol adapters preserve their external contracts. No migration,
Event version, handshake version, dependency or new runtime feature is
needed. Historical evidence and published v0.0.2 instructions retain their
original text. This proposal stage changes only these artifacts and the
glossary; implementation remains pending review.
