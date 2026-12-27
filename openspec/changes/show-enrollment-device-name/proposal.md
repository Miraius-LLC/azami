# Show the requesting machine during Node approval

## Why

An administrator currently sees a dash for the requesting machine. A
self-reported machine name helps them review the registration before approving.

## What Changes

- Include the local machine name in the existing enrollment label when available.
- Mark the name as self-reported and unverified, and remind the administrator
  to approve only a registration they know was started on the intended machine.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `worker-connection`: Identify the requesting machine in the approval preview.

## Impact

The requesting CLI, approval preview, and English and Japanese text change.
The approval proof, RPC fields, and Ledger schema stay the same.
