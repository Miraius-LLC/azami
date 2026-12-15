## Why

An explicit Task list fixes the scope of a wait when it starts. In one
operational case, the coordinator missed a Report on a newly issued Task for
69 seconds. Keeping an external list and cursor or restarting the wait after
each Task duplicates work the Team ledger can do.

A coordinator also observed the same Result three times while leaving its Task
open. The explicit-target wait deliberately allows this, even with a cursor.
That behavior makes it hard to watch other Tasks without editing the list.

## What Changes

- Let a verified coordinator omit Task IDs from `azami task wait` to watch their
  own open Tasks in the selected Team, including work issued during the wait.
- Return one matching Report with its body and a continuation cursor. In this
  mode the cursor suppresses already returned Results as well as Progress.
- Preserve explicit-target waits and their existing cursor contract.

## Capabilities

### New Capabilities

### Modified Capabilities

- `formation-cli` — define targetless Task waits, authorization, and continuation.

## Impact

The CLI, prepared read protocol, Server wait handler, and Application report
selection change. Reuse the existing held-wait and body-read paths. Update the
wait guide, command help, and coordinator skill with the continuation workflow.
Begin the implementation after the shared Execute snapshot and Message
shared-entry work land. This proposal makes no changes to the ledger format.
