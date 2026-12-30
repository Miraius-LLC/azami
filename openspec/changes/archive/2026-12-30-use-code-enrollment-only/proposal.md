## Why

Version 0.0.3 starts with a fresh Ledger and matching Server, Worker, and CLI
builds. This cutover can replace manual credential transfer with approval-code
enrollment. Before retiring the old inputs, Azami needs a server-local path
for the first Operator and recovery, and Windows needs protected storage for
code-enrolled Client credentials.

## What Changes

- Keep bootstrap authority behind a deployment-bound local endpoint. Only
  the Server administrator may approve requests that include Client access,
  revoke another Client credential, or reset the registry. An enrolled
  Operator may approve Worker-only requests, revoke Workers at the same
  origin, and revoke the exact Client credential used for the call.
  The local administrator can verify that credential's status after
  a lost response and retains bootstrap retirement history across resets.
- Store code-enrolled Operator and combined credentials on Windows using the
  Credential Manager boundary already used by the native Worker.
- Move ordinary commands, setup, the picker, and automation to stored
  enrollment credentials. Replace the localhost pairing tutorial with HTTPS.
- Retire legacy pairing and static Worker credentials, manual token input,
  `AZAMI_TOKEN` selection, the two legacy rebind targets and their replay
  encodings, and ordinary API access with bootstrap authority at the v0.0.3
  cutover. Preserve the distinction between Member exchange capability
  mismatch and rejection of an enrolled Worker.

## Capabilities

### New Capabilities

- `code-enrollment-only`: Define the enrollment authority boundary, Client
  storage and selection, and acceptance on the fresh v0.0.3 Ledger.

### Modified Capabilities

- `worker-connection`: Keep approved Worker join, same-origin replacement,
  recovery, and revocation while retiring manual pairing.
- `cli-failures`: Direct users from retired credential inputs to enrollment
  without exposing secret values.

## Impact

The change affects Server enrollment and authorization, shared clients,
configuration, credential storage, CLI and diagnostics, setup, the picker,
bindings, fixtures, and release documentation. The Ledger baseline refresh
and this retirement ship in the same cutover. The prior Ledger, binaries,
configuration, credential and pending stores, and service wiring remain the
rollback set. Use separate HTTPS origins for cutover and rollback unless
native tests prove equivalent store isolation at the same origin. ADR 0003 records the one-time
exception to consecutive-release retirement.
