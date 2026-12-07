# Proposal

## Why

Agents in a Formation need to receive Messages through the Worker on
their Node. Native queues, session input, and terminal handoff expose
different evidence, so the Worker needs a common way to report what
happened and avoid duplicate input.

## What Changes

- Add a reusable Rust handoff and evidence interface in `azami-message`.
- Add a small `azami-agent-runtime` package for the runtime identification
  and built-in versioned TOML definitions used to select candidate routes.
- Deliver text to verified Claude Code and Codex sessions through their
  native paths, with Herdr text handoff requiring a host-enforced
  expected-session precondition proposed for the upstream Herdr API.
  Release acceptance requires both native routes and visible deferral
  for hosts without that precondition.
- Add `azami install hooks` and correlate agent acceptance with the
  original Delivery and session.
- Expose deferred delivery through ledger-backed status or inbox.
  Render stored Member guidance in the Worker using the Run's
  communication language.
- Connect those outcomes to the existing Delivery and Receipt protocol
  and make reconnect reconciliation read-only with respect to agent input.
- Keep CLI and MCP sends on the central API with shared command identity.

## Capabilities

### New Capabilities

- `message-delivery`: Worker-side text handoff and receipt evidence across
  supported agent runtimes.

### Modified Capabilities

None.

## Impact

The change affects the Worker, bundled Herdr provider, reusable Rust
packages, and their workspace dependency rules. It uses the existing
server ledger and receipt RPC. Implementation follows the public plugin
crate rename and the v0.0.2 configuration and client changes. The
repository language, presentation and MCP interfaces are coordinated with
`add-shared-config`, `add-localized-messages`, `add-herdr-formation-picker`, and
`define-mcp-tools`.
