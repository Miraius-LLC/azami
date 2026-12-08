# Proposal

## Why

Agents in a Formation need to receive Messages through the Worker on
their Node. Native queues, session input, and terminal handoff expose
different evidence, so the Worker needs a common way to report what
happened and avoid duplicate input.

## What Changes

- Add a reusable Rust handoff and evidence interface in `azami-message`.
- Use `azami-agent-runtime` definitions to select candidate routes.
- Deliver text to verified Claude Code and Codex sessions through their
  native paths, with Herdr text handoff requiring a host-enforced
  expected-session precondition proposed for the upstream Herdr API.
  Release acceptance requires both native routes and visible deferral
  for hosts without that precondition.
- Add `azami install hooks` and correlate agent acceptance with the
  original Delivery and session.
- Expose deferred delivery through ledger-backed status or inbox.
  Store Member guidance keys and named arguments in the Delivery
  record for the Worker renderer supplied by `add-localized-messages`.
- Extend the Worker protocol with durable correlation binding and
  Receipt evidence. Keep reconciliation read-only with respect to
  agent input.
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
crate rename and the configuration and client changes. Use
`extend-plugin-host-services` and `connect-workers-to-server` at the
Worker boundary. Consume the Run tag and rendering contracts from
`extend-run-lifecycle` and `add-localized-messages`. Status and inbox
follow `expose-formation-cli`, with the picker and MCP retaining their
own presentation and authorization contracts.
