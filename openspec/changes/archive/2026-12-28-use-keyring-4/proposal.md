# Proposal

## Why

Adopt keyring 4 for saved Client credentials before the v0.0.3 cutover. The public release starts with a new server origin and fresh Worker enrollment, which lets operators keep the old deployment intact for rollback.

## What Changes

- Use the keyring 4 platform adapter on macOS and Linux. Keep protected file storage available on Linux without a usable session keyring.
- Explain how to enroll against the new origin and how to recover from missing or rejected Worker credentials. Preserve the old deployment's stored credentials and enrollments.
- Keep the existing command surface and credential precedence.

## Capabilities

### Modified Capabilities

- `shared-config` gains explicit credential storage and recovery behavior for the fresh cutover. Its current requirements are in `add-shared-config`; the Worker pairing protocol remains in `worker-connection`.

## Impact

The changes are confined to the local credential adapter, Worker startup diagnostics, release documentation, and dependency and license records. The server protocol and Ledger schema stay as they are.
