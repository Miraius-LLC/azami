# Proposal

## Why

Agents that use MCP need a stable way to act on a Formation Run. The
[agent integration design](../../../docs/architecture/agent-and-shell-integration.md)
defines how providers launch azami. This change defines the operations
they can discover and call.

## What Changes

- Publish a Phase 1 tool allowlist for Formation work and read-only Node
  discovery.
- Derive tool schemas from the types used by the corresponding CLI
  commands and their JSON results.
- Reuse the CLI failure report and the shared client for tool calls to the
  central server.
- Route mutations through the Run ledger's command result contract. Keep
  version 1 payloads compatible and use the shared ledger write boundary
  for credential rejection.

## Capabilities

### New Capabilities

- `mcp-tools` makes selected Formation operations available over stdio MCP.

## Impact

Implementation touches the MCP and CLI libraries and their composition
in the azami executable. It depends on the corresponding CLI operations,
central API methods, and the
[CLI failure](../define-cli-failures/specs/cli-failures/spec.md) and
[Run ledger](../persist-run-ledger/specs/run-ledger/spec.md) contracts.
