## Why

CLI, Worker, and MCP need a shared way to connect to the central server,
handle credentials, and recover from interruptions. Herdr needs the same
behavior when requesting a server operation through its host. The
CLI-hosted Herdr picker reads the server's view of Worker observations
through the shared client.

## What Changes

- Define `packages/client` (`azami-client`) as the shared Connect client.
- Define endpoint, credentials, version negotiation, deadlines, retry
  safety, typed failures, and the client side of enrollment.
- Keep localized output, Worker reconciliation, and plugin host interfaces
  with their existing owners.

## Capabilities

### New Capabilities

- `server-client`: Shared transport, authentication, and recovery behavior
  for central server calls.

## Impact

Implementation will add a client library and wire it into the calling
surfaces. It will update ADR 0002 and the workspace dependency rules for
the configuration dependency. This change proposes the contract.
