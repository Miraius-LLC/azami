# Design

## Context

The server owns Run state and dispatches Deliveries over the Worker
stream. [ADR 0004](../../../docs/adr/0004-delivery-and-state.md#worker-and-delivery)
and the [Worker protocol](../../../packages/protocol/proto/azami/v1/formation.proto)
already distinguish dispatch acceptance, pane handoff, and agent input
acceptance. The
[research record](../../../docs/experiments/decisions/worker-message-delivery.md)
compares the evidence available from native and terminal transports.

## Goals / Non-Goals

**Goals**

- Deliver a text Message to an existing, identified agent session.
- Use one reusable handoff API and a small runtime descriptor to support
  Claude Code native session input, the Codex native queue, and Herdr.
- Preserve evidenced stages and reconcile interrupted Deliveries.

**Non-Goals**

A second message store, a file watcher, an A2A task model, remote store
sync, history export or import, new hook installation, forced wakeups,
and additional native runtimes.

## Decisions

### Keep generic packages at the Worker boundary

`packages/message` (`azami-message`) exposes a versioned public Rust
API for one bounded text handoff and read-only evidence lookup. The
caller supplies a correlation key, an opaque destination, the text and
a deadline. The adapter returns generic evidence and distinguishes
confirmed handoff, proven non-submission and uncertainty. Evidence
includes its source and an observation time when available. Worker code
maps the Formation Delivery and verified target into these inputs and
maps the outcome back into the existing Receipt RPC. Endpoints and
runtime-specific I/O stay in the adapters.

`packages/agent-runtime` (`azami-agent-runtime`) exposes stable IDs
`claude-code` and `codex`, canonical product names, optional recognized
versions, and typed capability facts for those runtimes. The integration
can discover a version from a supported command or handshake. Session
availability is separate and requires verification. Unrecognized
versions or capabilities stay unknown. The runtime describes a
program hosting an agent session. Member, Worker, and Node retain
their existing Formation meanings.

Keep both packages independent of each other and free of workspace
dependencies. The Worker consumes them and owns route selection. Wrap
Herdr through the public plugin contract, with Herdr I/O staying in the
bundled provider. Keep the provider's workspace edges limited to
`packages/plugin` (`azami-plugin`). External callers can implement the handoff
interface for other uses. Add the narrow allowed Worker edges and
dependency checks, and record the boundary in
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
during implementation.

### Keep delivery and presentation separate

The sibling `add-localized-messages` change uses the plural
`azami-messages` for locale-free presentation keys and named values.
The singular `azami-message` handles text handoff and evidence.
`azami-i18n` may use the presentation keys package and remains
independent of the delivery and runtime packages. Keep Formation and
Herdr types, Role wording, and display rendering in their callers.
The reusable APIs do not depend on either `domain/formation` or
`plugins/herdr`.

Preserve the CLI-based renderer in `add-herdr-formation-picker`.
It uses shared locale selection, preserves Role names, and translates
surrounding Azami-authored UI text. The picker uses canonical runtime
product names whenever it displays a runtime. Message bodies pass
through unchanged, and API error facts, Receipt data, and operational
logs remain locale-independent.

### Select one eligible path and record its evidence

Use verified native session input for Claude Code and the verified
native queue for Codex. Use Herdr when the same eligible destination is
verified and the native path is unavailable or can prove it submitted
no input. Consider that fallback in the same handoff, under server
policy. Keep an ambiguous submission on its original path for evidence
lookup. Recheck the destination binding before acting on an earlier
offer or before falling back.

The server records `sent`. Herdr input acknowledged for the verified
pane can support `received`. A socket write, EOF, or Codex queue
insertion alone cannot establish `turn_started`. In native paths,
record only the stages supported by request-bound evidence. Agent
hook evidence must match the Delivery and session, and stale or
unrelated observations leave the missing stage unresolved. A screen
read or a move to working can help diagnose an attempt.

Use the existing `HAND_OFF` and `RECONCILE` offer actions. Reconcile
using the stable Delivery ID, referring to the original target binding
and any verifiable local evidence. Retrying the receipt RPC uses the
original command ID. When evidence has been lost, retain uncertainty
and leave recovery to the server's Delivery policy.

### Retain the central API for agent-facing tools

`azami_send` and `azami_inbox` in `define-mcp-tools` use the same
central client intents as the CLI. The send result includes Message
identity and the recorded Delivery outcome for that command. The
server authorizes Run recipients and persists Message content through
the existing ledger boundary. MCP enables an agent to send or read
without taking over the Worker or opening a native session directly.

## Risks / Trade-offs

- Native endpoint support varies by runtime, version, and session. An
  unsupported or unverifiable endpoint lowers coverage to the verified
  Herdr route or defers delivery.
- A Worker can lose evidence after sending input. Ledger idempotency
  does not make local input exactly-once. A read-only reconciliation can
  preserve evidence when present and expose uncertainty otherwise.
- A direct Herdr call would require fewer initial interfaces. A single
  generic port supports all three routes without expanding the public
  plugin contract to include Formation-specific types.
