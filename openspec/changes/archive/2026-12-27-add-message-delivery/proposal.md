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
  native paths. Release acceptance requires both native routes and
  visible deferral when none can hand off. The
  [guarded Herdr text follow-up](../2026-12-27-deliver-guarded-herdr-text/proposal.md)
  tracks future host submission. Prepend the verified Assignment context
  and Report command to those native prompts on the Worker.
- Add `azami hooks install` and correlate agent acceptance with the
  original Delivery and session. Bind the installed Codex hook to the
  selected local Worker socket so an App Server with a different
  environment can still report acceptance.
- Expose deferred delivery through ledger-backed status or inbox.
  Recorded guidance and Worker rendering during live Delivery are
  tracked in [workflow localization](../2026-12-28-localize-formation-workflow/proposal.md).
- Extend the Worker protocol with durable correlation binding and
  Receipt evidence. Keep reconciliation read-only with respect to
  agent input.
- Keep CLI sends on the central API with shared command identity.
  Formation MCP sends follow after v0.0.2. The
  [runtime quota follow-up](../../../../docs/roadmap/v0-0-3.md#next-release-verification)
  tracks notices from explicit session-bound runtime rejections.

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
Worker boundary. The workflow localization follow-up tracks the Run
tag and recorded guidance inputs. Status and inbox
follow `expose-formation-cli` and provide outcomes to the picker.
