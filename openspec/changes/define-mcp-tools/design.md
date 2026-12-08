# Design

## Tool registration

Register a fixed set of named operations, with one tool per intent. An
agent can report work, communicate, observe a Run, and coordinate the
next Assignment. Node inspection helps coordinators select eligible
resources. Member seating remains a CLI operation because attachment to
an existing pane is part of operator setup. The allowlist also keeps
local configuration and other lifecycle actions outside the agent tool
surface. Use the CLI for acknowledgment, closure, handover, review
evidence, and history search (`recall`) as those operations become available.
Formation MCP tools follow after v0.0.2 and use the same server operations
as the CLI.
Installation, registration, and reconciliation follow the existing
[agent integration design](../../../docs/architecture/agent-and-shell-integration.md)
and [ADR 0006](../../../docs/adr/0006-plugins.md).

## Shared command types

Use the same Rust argument records that back the selected clap commands.
Each record owns its JSON field names and value types. Apply the same
defaults and validation in both adapters. Define defaults once in the
shared operation logic. Compare clap parsing, JSON decoding, and the
advertised schema in parity tests, including omitted values and defaults.
CLI parsing handles shell syntax, global display flags, and local input
sources before invoking the typed operation. For example, the CLI can read
a Formation file into the shared TOML text value that MCP receives inline. Both adapters then pass
the same value to the server. Resolve caller context and other observable
identifiers through the same path. Tool arguments never carry credentials,
connection overrides, CLI flag strings, or shell command lines.

Generate JSON Schema from the argument records and the types used in CLI
JSON output. The output schema has an object root with two alternatives
generated from the typed results. Success wraps the CLI success object
under `result`. Failure serializes the shared failure report directly at
the root, with `code` required and no `result` field. Return the same object
in structured content and as JSON text for clients that consume text
results.
See the [MCP tool result contract](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#tool-result).

## Command identity

The calling agent supplies a stable `command_id` for each mutating tool
call. The shared client forwards it unchanged. Read-only tools omit it. If
the response is lost, the caller resubmits the same ID and typed inputs
under the same authorized actor. An explicit failure carries the shared
`retry_safe` decision and next commands.

The central server authorizes the operation and uses the
[Run ledger contract](../persist-run-ledger/specs/run-ledger/spec.md) to
look up the recorded result or commit a new command. Command identity is
deployment-wide. The Run, ordered transitions, and each actor's member
and role determine intent. The original event IDs, times, sessions,
Nodes, and causation IDs are delivery facts that survive a matching retry.
SQLite commits new events and their command result range atomically. It
reconstructs a matching result from the original events through the
command's last sequence, so later changes to the Run do not change the
replayed outcome. A different intent using that ID yields a command
conflict with no writes. A legacy ID on a single event can be retried
under the same intent check. An ambiguous legacy ID is a conflict.

Record the effect once at the server. A replayed send returns the original
Message identity and the Delivery outcome recorded for that command.
A later Delivery observation belongs to a separate read. The MCP adapter
keeps no separate command result store and supplies no write fallback
when the configured ledger backend cannot persist a command.

## Ledger payloads and the write boundary

The tool schemas describe shared operation inputs and results. The storage
adapter encodes ledger events separately, using the frozen version 1
payload for version 1 transitions and the stored schema version during
replay. The wire contract can evolve without changing those bytes.

MCP mutations use the
[shared ledger write boundary](../persist-run-ledger/specs/run-ledger/spec.md#requirement-reject-credentials-at-the-ledger-write-boundary)
used by the CLI. It covers caller-supplied text in the event envelope
and encoded payload, including Assignment summaries and acceptance
conditions, Formation defaults from inline TOML, and event metadata.
A recognized credential yields `ledger_contains_secret` with a fixed
message and no committed events or command result. The server applies
the rules once, at the common write boundary. Earlier events and
matching command retries use the original stored events for replay.

[ADR 0004](../../../docs/adr/0004-delivery-and-state.md#phase-1-ledger-data)
requires secrets to stay out of persisted records. For lifecycle events,
the ledger rejects the write so callers can correct the credential while
preserving the meaning of Formation defaults and Assignment text.
Retained content follows its own redaction and retention rules.

## Composition and failures

Keep the rmcp server and generic typed registration interface in
`apps/mcp`. The thin `apps/azami` executable binds CLI argument, result,
and failure types to that interface and supplies the classification and
serialization adapter. This keeps `apps/mcp` independent of `apps/cli`
and leaves runtime MCP handling in `apps/mcp`. Both paths call the same
`packages/client` operations and leave authorization and ledger changes
to the central server. See
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md) and
[ADR 0005](../../../docs/adr/0005-storage-and-speed.md).

The
[CLI conventions](../../../docs/conventions/cli.md#agent-first-interface)
and [CLI failure contract](../define-cli-failures/specs/cli-failures/spec.md)
define the shared failure report. For a named tool that rejects arguments
or fails during execution, return `code`, `message`, `retry_safe`,
`next_commands`, and `exit_code` at the root of structured content with
`isError: true`. Serialize the same record as JSON text. The exit code
describes the equivalent CLI invocation. An individual tool failure leaves
the stdio MCP session running. Reserve JSON-RPC errors for protocol faults
such as malformed requests or unknown tools. Use the existing client
authentication and TLS contract.
See [ADR 0003](../../../docs/adr/0003-protocol-transport-and-auth.md) and
the [MCP error handling rules](https://modelcontextprotocol.io/specification/2025-11-25/server/tools#error-handling).

## Dependencies

Each listed operation needs its typed CLI definition and matching central
API before registration. State-changing tools also require the server's
command result contract and shared credential rejection boundary. Add any
missing operation through those shared contracts before publishing the
complete Phase 1 allowlist.

Extend the shared CLI failure catalog before registering a tool that can
return a command conflict (`ledger_command_conflict`), a denied operation
(`permission_denied`), or a credential rejection (`ledger_contains_secret`).
These failures mark the unchanged invocation as unsafe to retry. A
command conflict directs the caller to inspect the original operation
before using a new ID for genuinely different work. A denied operation
directs the caller to obtain access before trying again. A credential
rejection directs the caller to remove the credential. Define the exact
nonzero exit status and corrective commands for each kind in the shared
CLI catalog. The tools reuse the same values.
