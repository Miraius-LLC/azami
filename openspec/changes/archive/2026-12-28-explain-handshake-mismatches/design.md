## Context

The handshake already sends the Server's supported wire range and capabilities. A missing capability can also reflect configuration.

## Decisions

- Keep negotiation and authorization where they are. Carry the local range, the received range, and any missing required capability to the CLI only for the diagnostic.
- Name the older component only for valid disjoint ranges. On a compatible range, name the missing capability without inferring age. For indeterminate results, show the available ranges and suggest checking both executables.
- Keep `azami --version` as the sole next command for these diagnostics. JSON keeps its existing fields and English message.
