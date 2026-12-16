## Why

An explicit Task list fixes the scope of a wait when it starts. In one
operational case, the coordinator missed a Report on a newly issued Task for
69 seconds. Keeping an external list and cursor or restarting the wait after
each Task duplicates work the Team ledger can do.

A coordinator also observed the same Result three times while leaving its Task
open. The explicit-target wait deliberately allows this, even with a cursor.
Coordinators need a simple way to close work after checking a Result and to
read on when they leave that work open.

## What Changes

- Let the current coordinator omit Task IDs from `azami task wait` to watch
  all readable open Tasks in the selected Team, including work issued by a
  previous coordinator or added during the wait.
- Return one matching Report and its body. For a Result, show how to close
  the Task after review. The same wait command then picks up the remaining
  work. Offer a cursor for reading on while leaving the Task open.
- On timeout, explain whether the last check found an eligible Task and
  provide the same wait command and a Task list command.
- Preserve explicit-target waits and their existing cursor contract.

## Capabilities

### New Capabilities

### Modified Capabilities

- `formation-cli` — define targetless Task waits, authorization, and continuation.
- `team-interface` — preserve explicit write targets while allowing targetless wait.

## Impact

The CLI, prepared read protocol, Server wait handler, and Application report
selection change. Reuse the existing held-wait and body-read paths. Update
the wait guide, command help, and coordinator skill. Begin the implementation
after the shared Execute snapshot and Message shared-entry work land.
This proposal makes no changes to the ledger format.
