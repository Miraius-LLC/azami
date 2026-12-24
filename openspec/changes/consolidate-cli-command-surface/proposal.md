# Proposal

## Why

Azami now runs matching CLI, Worker, and Server builds. Duplicate spellings
and instructions for retired enrollment make ordinary commands harder to
discover and can lead people to recovery commands that cannot succeed.

## What Changes

- **BREAKING** Keep one invocation for each covered intent. Remove
  duplicate target flags, plural and `ls` aliases, the separate target
  listing, the sent-list mode flag, and the unused Worker code flag.
- Keep current seating discovery under `pane list` and resolve Message
  recipients from a positional selector under the existing authority.
- Correct stale HTTPS, Worker origin, and Node ID diagnostics. Remove dead
  pairing prompts, failure variants, and translations.
- Remove obsolete old-peer negotiation and unreachable Unix wait
  fallback. Keep the matching-version Windows wait path.
- Settle expired, unresolved input on the Server and notify the sender.
  Retire the manual input-abandonment command.
- Put the protected Server-local Node commands under `server node`.
  Apply Ledger schema changes at Server startup and retire the standalone
  migration command.
- Ship the parser, generated help, public guides,
  generated next commands, and bundled skills together.

## Capabilities

### New Capabilities

- `canonical-cli-surface`: Define the current invocation forms and the
  required authorization and recovery outcomes after retiring duplicates.

### Modified Capabilities

- `formation-run-lifecycle`: Replace manual input abandonment with
  automatic unknown-outcome recording and notification.
- `team-names`: Apply explicit Team-ID confirmation to the remaining
  irreversible Team commands.
- `cli-failures`: Classify and explain startup migration failures using
  the remaining Server entry points.

## Impact

CLI parsing and presentation, Worker configuration selection, shared
Formation entry, Message recipient selection, and their local and
integration tests. The separate Operator work owns the Operator
commands, flags, credentials, and RPCs. This change only corrects the
invalid Node ID wording used by Worker revocation.

Retire the duplicate Member show selector, caller-selected page sizes on CLI reads, and the remaining command aliases. The canonical commands keep their existing defaults and cursor-based continuation.
