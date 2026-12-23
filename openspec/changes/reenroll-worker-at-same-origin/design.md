## Context

Worker join rejects an existing credential unless the caller asks to
preserve its Node through replacement. Replacement first inspects the old
credential, which a fresh Ledger cannot authenticate. Managed Receipt
intake also rejects a mismatch with the last selected Node, even though
the store already separates evidence by Node.

## Goals / Non-Goals

- Recover through the CLI after a deliberate Ledger rebuild at the same
  origin. Preserve the existing verified-Node replacement workflow.
- Keep existing approval, Server revocation, and per-Node Receipt rules.

## Decisions

1. Use the local equivalent of `operator forget`: `azami worker forget SERVER`
   clears the selected origin's active Worker credential using its
   platform storage. Canonicalize the explicit origin, use the existing
   Worker enrollment lock, and report success only when removal is
   confirmed. An absent credential is success. Preserve pending enrollment
   state, the saved Worker origin, Client credentials, and trust. The
   command makes no Server request. It neither revokes the credential nor
   stops a running Worker. After a known fresh-Ledger cutover, use the
   normal join and restart the managed Worker.
2. At managed Receipt attach, allow a verified child on the same origin
   to select its authenticated Node when no other child is attached. Use
   the existing per-Node directory and origin lock. Prepare the matching
   queue before publishing the selection so an I/O failure cannot mix
   the old and new pending evidence. A detached child's claims and
   process authorization remain invalid.

## Risks / Trade-offs

Forgetting a working credential removes this installation's way to prove
its existing Node. Keep the operation explicit and distinguish it from
`--replace` in help and the runbook. Old Receipt evidence remains stored
under its original Node for recovery if that identity returns.
