# Proposal

## Why

Repeating `hooks install` from another environment can reconstruct a
different Codex home or Worker receipt socket. The existing conflict protects
the old hook, but users need the original environment to converge it.

## What Changes

- Record independent ownership evidence for generated hook entries and
  preserve verified Codex routing on repeated installation.
- Reconcile interruptions between provider settings and ownership record
  publication. Preserve ambiguous entries and user edits.
- Continue using the existing hook commands and Stage 1 verification rules
  when ownership evidence is unavailable.

## Capabilities

### New Capabilities

- `codex-hook-routing-ownership`: Verified saved routing and recoverable
  ownership record publication.

## Impact

This is the former task 2.5 of `converge-local-installations`. It changes
local hook installation only and has no dependency on Worker activation.
The Stage 1 ambient route comparison remains the fallback where independent
ownership evidence is unavailable.
