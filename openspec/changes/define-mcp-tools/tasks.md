# Tasks

## 1. Compose the command contracts

- [ ] 1.1 Bind the selected clap argument records and CLI JSON response
  types to a typed tool registration interface. Prove schema parity for
  fields, defaults, validation, and result serialization.
- [ ] 1.2 Wire the shared client for MCP Formation operations and the
  shared failure report through the executable composition without adding
  dependencies between the CLI and MCP libraries. This includes
  [shared client task 1.2a](../add-server-client/tasks.md).
- [ ] 1.3 Define the shared CLI code, retry safety, corrective commands, and
  nonzero exit status for command conflicts, denied operations, and ledger
  credential rejections before registering tools that can return them.

## 2. Serve the Phase 1 tools

- [ ] 2.1 Serve the allowlist over stdio with rmcp once the paired CLI and
  central API operations are available. Serve the allowlisted lifecycle
  entry points through the shared application operations and their
  authorization policy. Exercise discovery and a successful call for
  each tool through a test MCP client. This includes
  [Run lifecycle task 6.1a](../archive/2026-12-24-establish-formation-run-lifecycle/tasks.md#6-shared-application-and-seating).
- [ ] 2.2 Verify that unknown tools produce protocol errors and that invalid
  tool arguments and denied server operations return the shared actionable
  failure report. Compare all fields with the equivalent CLI failure, in
  structured content and JSON text. Check that the session stays open.
  For the MCP portion of [shared client task 2.2](../add-server-client/tasks.md#2-verify-the-contract),
  compare failure classification with the CLI for lost responses after
  commit, unsafe retries, command conflicts, and exhausted deadlines.
  Confirm that an uncertain mutation without resend safety produces
  neither a retry nor a retry command.
- [ ] 2.3 Retry a mutating tool call with the same command ID after a lost
  response and later lifecycle activity. Verify the original outcome and
  unchanged ledger, including a matching retry across CLI and MCP. Reuse
  the ID for different intent and verify a command conflict with no writes.
- [ ] 2.4 Compare representative CLI JSON and MCP results against the same
  server fixtures. Cover inline Formation TOML, a report, and a read-only
  inbox call. Verify that authorization and the recorded ledger outcomes
  agree across the two entry points. Verify equivalent outcomes for
  shared CLI and MCP intents, carrying
  [Formation CLI task 3.2a](../archive/2026-12-24-expose-formation-cli/tasks.md#deferred-after-v002).
- [ ] 2.5 Exercise the common ledger credential rejection through Assignment
  text, inline Formation defaults, and caller-supplied event metadata. Verify
  the shared `ledger_contains_secret` report, the absence of submitted text
  from diagnostics, and that no events or command result are committed.
- [ ] 2.6 Exercise a tool read and a matching command retry using stored
  version 1 events. Verify that replay uses their stored schema version,
  leaves their bytes unchanged, and skips the new-write credential check.
- [ ] 2.7 Once the authorized CLI and RPC send intent is available, verify
  that MCP uses the same send intent, command identity, verbatim Message
  body, and recorded Delivery outcome as the CLI. This carries
  [Message Delivery task 3.1a](../add-message-delivery/tasks.md#deferred-after-v002)
  and depends on its CLI and RPC task 3.1.
