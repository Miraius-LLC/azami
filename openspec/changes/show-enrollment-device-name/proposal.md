# Approve a Node with its code and a reviewed machine name

## Why

An administrator currently sees a dash for the requesting machine. A
self-reported machine name helps them review the registration before approving.
They also copy a verification phrase that the requester shows beside the code.
Anyone who can forward the code can forward the phrase, so it adds a step
without showing which machine made the request.

## What Changes

- Include the local machine name in the existing enrollment label when available.
- Mark the name as self-reported and unverified, and remind the administrator
  to approve only a registration they know was started on the intended machine.
- Remove the verification phrase. Approve the reviewed request by typing `y`.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `worker-connection`: Identify the requesting machine in the approval preview.

## Impact

The requesting CLI, approval preview, and English and Japanese text change.
The verification phrase leaves the RPC messages
and new enrollment records. The code length, expiry, single use, and attempt
limits stay the same. The Ledger tables stay the same.
