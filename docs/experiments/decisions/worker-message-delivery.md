+++
date = "2026-12-07"
area = "Architecture"
title = "Deliver Messages through a Worker-side adapter"
status = "Adopted"
experiment = "Inspect the Worker, Delivery protocol, local agent messaging approaches, and Herdr's documented prompt behavior at Azami snapshot b3e674d."
result = "Socket writes and queue insertion provide transport evidence. Guarded Herdr handoff and end-to-end agent acceptance are unverified. Performance: not measured."
reason = "A small Worker-side boundary can reuse the server's Delivery and Receipt contracts while keeping agent-specific transport details local to the Node."
+++

# Deliver Messages through a Worker-side adapter

For v0.0.2, add a small `packages/message` crate (`azami-message`,
imported as `azami_message`) with a public, reusable text handoff
interface. The Worker is its first caller, with adapters for Claude
Code native session input, the Codex native queue, and existing Herdr
agent input. Add `packages/agent-runtime` for the small set of shared
runtime facts needed to select those paths. Keep Formation Message
identity, dispatch, history, and retry authority in the central server. The name follows the
[repository naming convention](../../conventions/naming.md).

This recommendation is based on source and documentation inspection.
The repository baseline is `b3e674d061a68d920cd7d59db656b1ceaa7b6ee0`.
The Worker entry point is still a scaffold at this baseline. No live
agent session was launched, and no delivery or replay was executed.

The [OpenSpec change](../../../openspec/changes/add-message-delivery/proposal.md)
records the proposed implementation contract.

## Evidence from local messaging

agmsg uses a shared local SQLite store in WAL mode as the durable
exchange for peers on the same machine. Sending writes a row and
inbox readers retrieve rows for their recipient. Readers and writers
share the relevant team's store. From the stored history, a new
session can recover context. The history command reads a bounded
selection of stored messages and does not send them again. The
default local path needs no external server. Remote synchronization
and the resident notifier are opt-in.
[agmsg README](https://github.com/fujibee/agmsg/blob/c3ba0e2e73a4d2ee1688c24d7bfd4b7450cdc647/README.md),
[llms.txt](https://github.com/fujibee/agmsg/blob/c3ba0e2e73a4d2ee1688c24d7bfd4b7450cdc647/llms.txt),
and [history implementation](https://github.com/fujibee/agmsg/blob/c3ba0e2e73a4d2ee1688c24d7bfd4b7450cdc647/scripts/history.sh).

| agmsg mode | Mechanism at the inspected revision |
| --- | --- |
| `turn` or `off` | Check the inbox through a turn-end hook or only on explicit request. Runtime support varies. |
| `monitor` or `both` | Claude Code's SessionStart can set up a Monitor that streams inbox changes. Combined mode retains a turn-end check as a safety net. |
| Codex legacy Monitor | An app-server bridge associated with the CLI session reads unread rows and submits input as a turn for that thread. This path depends on the launch and session environment. |
| Optional `agmsgd` | The local service uses Claude Code's cross-session socket or the Codex queue to send an inbox notice. The recipient reads the actual Message from the store. |

The separation of durable data from recipient-specific wakeups is
useful. Azami already has a durable authority and a Worker stream
across Nodes. A second shared store, notifier daemon, or history
importer would duplicate state and recovery for this release.
[Delivery modes](https://github.com/fujibee/agmsg/blob/c3ba0e2e73a4d2ee1688c24d7bfd4b7450cdc647/README.md#delivery-modes)
and [Codex legacy bridge](https://github.com/fujibee/agmsg/blob/c3ba0e2e73a4d2ee1688c24d7bfd4b7450cdc647/docs/codex-monitor-beta.md).

## What fits from agent-bus

The agent-bus README describes one Rust binary and a shared SQLite WAL
file. Each session starts its own stdio MCP server process as a client
of the common store. A sender uses a `team/alias` identity. A send
updates the recipient's inbox flag and an external watcher, such as a
Claude Monitor or `fswatch`, can notify an idle session. The public
message shape carries a `task_id` and task lifecycle states. Its
design spec discusses an HTTP broker and a future A2A northbound
interface, beyond the stdio implementation described in the README.
[agent-bus README](https://github.com/tanguc/agent-bus/blob/cb3c040c5bc82670d0b0784d3f8ba4a907faed4d/README.md)
and [design spec](https://github.com/tanguc/agent-bus/blob/cb3c040c5bc82670d0b0784d3f8ba4a907faed4d/SPEC.md).

| Idea | v0.0.2 decision |
| --- | --- |
| MCP as a common agent-facing entry | Keep `azami_send` and `azami_inbox` on the existing stdio surface. Call the central API through the same client as the CLI. This lets MCP-capable agents initiate sends and read inboxes independently of their inbound transport. MCP tool results provide no evidence that an idle recipient was interrupted or accepted a turn. |
| Doorbell file and external watcher | Keep the useful distinction between durable content and a notification. Defer flag files and watchers. They require a separate process or hook lifecycle and a changed flag cannot establish a Delivery Receipt. Use the Worker and the verified native or Herdr path for recipient handoff. |
| A2A-shaped task states | Keep independent identities and lifecycle facts. `submitted` resembles dispatch and `working` can describe activity, but neither establishes pane handoff or a matching agent-side Receipt. `completed` and `failed` describe work outcomes, which belong to Assignment reporting. Retain the existing Message, Delivery, Receipt and Assignment types. Defer any A2A protocol edge until there is a specific interoperability need. |
| Shared file and alias identity | Keep the central ledger and authorized Run recipient binding. The existing Worker stream can span Nodes. A local SQLite bus and alias namespace would add a second routing authority. |

## Evidence at the recipient

- **Claude Code.** A bound cross-session socket can transfer input.
  A completed write or EOF shows transport progress. A matching
  agent-side submission receipt can prove the stronger input
  acceptance fact. Bind it to the Delivery and the intended session.
  A receipt for another session or another input leaves this Delivery
  unresolved. A timeout after a possible write does not establish
  that another send is safe.
- **Codex.** The native queue can accept input for a bound thread.
  Successful insertion does not show when it becomes a turn or that an
  idle thread woke up. An app-server bridge uses a different submission
  path and would require its own correlation and capability verification.
  A native response can help correlate transport progress. A matching
  agent hook receipt establishes input acceptance.
- **Herdr.** An acknowledged submission under a host-enforced
  session precondition could establish handoff to the intended pane.
  Herdr 0.9.5 exposes no such precondition in its bundled schema.
  Guarded handoff remains unverified. Successful input writes,
  screen text, and transitions to working are different observations.
  Herdr's wait observes agent lifecycle state and does not corroborate
  one specific turn. A timeout or stalled prompt can follow a completed
  write. Address a verified live agent in an existing pane and defer
  when the identity or readiness is unclear.
  [Herdr agent automation](https://herdr.dev/tui/docs/agent-automation/).

Do not use Worker process or peer-UID verification as proof of a Claude
Code sender's permission mode. These checks establish local endpoint
and seat identity. No supported provider contract was found that lets
an independent Worker assert that sender permission mode. Keep the
provider's default approval and report uncertain input as pending until
the original Delivery is resolved. The documented provider opt-in is an
inbound policy on the receiving session. See the
[Claude Code approval behavior](../../architecture/agent-and-shell-integration.md#claude-code-native-delivery-approval).

Source inspection confirmed that Codex v0.177.3 runs a pending
`SessionStart` hook inside the first interactive turn and awaits
synchronous hook execution. Azami receives `UserPromptSubmit` with a
matching Delivery frame and observed session ID to record
`agent_hook / turn_started`. If the seat identity is pending, the
operator completes one turn and refreshes the pane listing before
retrying. The source order is consistent with seating recovery. This
check covered the interactive route. See [the Codex turn](https://github.com/openai/codex/blob/rust-v0.177.3/codex-rs/core/src/session/turn.rs#L356-L396),
[hook execution](https://github.com/openai/codex/blob/rust-v0.177.3/codex-rs/core/src/hook_runtime.rs#L143-L207),
and [the Herdr seating walkthrough](../../../plugins/herdr/README.md#seat-the-panes).

## Package boundary

1. The server authorizes the sender and recipient in the Run, records
   the Message and dispatch acceptance, and offers the existing
   Delivery on the Worker stream. In the
   [Formation vocabulary](../../../CONTEXT.md#delivery-and-state), the
   Message is the communication and the Delivery is its handoff.
   [ADR 0004](../../adr/0004-delivery-and-state.md#worker-and-delivery)
   defines the evidence for each stage.
2. The Worker binds the offered pane to the intended live Member
   session on its Node. A Worker-side adapter maps the Formation
   Delivery ID and bound destination to the generic handoff interface,
   and maps facts back to the existing receipt RPC. The Worker owns
   the server connection and receipt policy.
   [Protocol Delivery and Receipt types](../../../packages/protocol/proto/azami/v1/formation.proto).
3. Publish a small reusable Rust API that accepts caller-assigned
   opaque correlation and destination values, text, and a deadline.
   Provide one bounded handoff operation and one read-only evidence
   operation for an earlier handoff. Return generic evidence and typed
   outcomes that distinguish a confirmed handoff, a proven
   non-submission, and uncertainty. Evidence can carry its source and
   observation time. The caller selects the adapter and interprets the
   evidence. External plugins and future features can use the same API
   with their own target bindings.
4. Keep `azami-message` and `azami-i18n` independent of
   `domain/formation` and `plugins/herdr`, including indirect
   dependencies. Keep Formation and Herdr types and vocabulary in the
   callers. A Worker-side adapter can wrap a Herdr provider through
   the public plugin contract. Keep Herdr I/O in the provider, with
   its workspace dependencies limited to the public contract. The
   v0.0.2 target uses `packages/plugin` (`azami-plugin`) after the
   v0.0.1 rename from `packages/plugin-api`.
   Keep Formation-specific labels and provider presentation at the
   respective callers of `azami-i18n`. When implementing, document
   both independent package boundaries in ADR 0002 and enforce them
   with the existing `xtask` dependency rules.
   [ADR 0002](../../adr/0002-layout-and-boundaries.md#workspace-dependency-rules).

The Worker evaluates the declared native routes for the verified live
session under the
[Message Delivery route conditions](../../../openspec/changes/add-message-delivery/specs/message-delivery/spec.md#requirement-select-a-verified-handoff-route).
Pass the resolved deadline through the public host service. Defer visibly and record a durable
coordinator notice if no route is eligible. If input may have been
submitted, retain the original path for evidence lookup.

The outcomes below map each observable fact into the Formation protocol.
| Result | What the Worker can record or do |
| --- | --- |
| Server accepted for dispatch | The server records `sent`. An accepted send command can return before the Worker hands off the Message. |
| Acknowledged Herdr submission guarded by the intended session | Report `received` with Worker provenance. Lifecycle and screen observations remain supporting evidence. |
| Claude Code native socket write | A completed write or EOF shows transport progress. Keep the outcome unconfirmed without evidence tied to the intended session and Delivery. A matching agent-side hook receipt can establish `turn_started`. |
| Codex native queue insertion | Successful insertion shows that the thread's queue accepted the input. Keep pane handoff and turn start unconfirmed on that fact alone. Only a matching agent-side hook receipt can establish `turn_started`. Treat unrelated turns and an idle thread as insufficient evidence. |
| Matching agent-side hook receipt | Report `turn_started` with agent-hook provenance. `received` requires independent Worker evidence of handoff to the target pane. |
| No handoff attempted | Preserve the reason, such as unsupported capability, a stale target, or a known rejection before input. Reevaluate eligible routes under the Message Delivery contract or visibly defer if none can hand off. |
| Possible handoff or weak evidence | Retain uncertainty. An ambiguous timeout, native queue insertion alone, or a write to an unverified destination does not authorize another submission or a stronger Receipt. Reconcile without submitting again. |

Herdr 0.9.5's bundled schema (version 1, read with
`herdr api schema --json`) declares no expected-session precondition on
`agent.prompt` or the `pane.send_*` input calls. Herdr text handoff
requires an upstream host-enforced expected-session precondition that
covers text and submission. Until the host provides that capability,
defer the Delivery. Record the outcome and reason in ledger-backed
status or inbox so the coordinator can see it even when a pushed
notice cannot be delivered. This finding comes from schema inspection.
Propose the precondition upstream. v0.0.2 acceptance requires live
delivery through both native routes and visible deferral on Herdr
hosts without the precondition.

The existing protocol separates `HAND_OFF` and `RECONCILE`. After a
disconnect, use the stable Delivery ID to correlate evidence and re-send
an already observed Receipt with the same command ID. If the Worker
crashes between input and receipt and there is no recoverable evidence,
leave that outcome unresolved. A repeated `HAND_OFF` does not justify
another input unless evidence confirms there was no earlier submission. Server command idempotency deduplicates
ledger effects. It provides no guarantee of exactly-once agent input.
This first release should recover evidence already available through
the Worker and provider boundary while preserving uncertainty when it
cannot. Pane reuse or a replaced session invalidates the old binding.

Remove the placeholder `azami mcp` command until the MCP tools can serve requests.

After v0.0.2, the [MCP contract](../../../openspec/changes/define-mcp-tools/specs/mcp-tools/spec.md)
makes `azami_send` a client of the same server intent as the CLI. It
returns Message identity and the Delivery outcome recorded for that
command. It does not acquire a worker-local endpoint or wait for a
native turn as a condition of success. Inbox and retained history use
server reads. Carry the submitted text unchanged through the delivery
boundary. Consistent with the localization design, the server returns
canonical error codes and structured arguments. Clients translate their
own presentation text. Receipts, IDs, and state codes are locale-independent.

## Quota notices after v0.0.2

Emit a quota-exhaustion notice only when an explicit runtime rejection
matches the current session. Silence, a timeout, and account usage
alone provide no session rejection evidence. Account usage can supply
advisory context. Keep the notice separate from Delivery Receipts and
any resend decision. Credential storage and account switching remain
with the user and agent runtime.

## Agent runtime identity

Add `packages/agent-runtime` (`azami-agent-runtime`) in v0.0.2.
The Worker has two native routes to choose between, and presentation can
reuse the same runtime identity. An **agent runtime** is the program
hosting a session, such as Claude Code, Codex, or Gemini CLI. A Formation Member occupies a seat, a Worker delivers
Messages on a Node, and the Node is the computer. A runtime can host
sessions outside a Formation.

Use the bundled runtime IDs and typed candidates from the
AgentDefinition change. Presentation clients preserve canonical
product names and localize surrounding labels.

Adapters observe the installed runtime version and native-route
availability for the verified session. The definition's version
identifies its data format. Its route identifies a possibility.
The Worker selects a native adapter only after checking the session
binding and live capability. Users manage installation and updates.
Record observed CLI versions for diagnosis and use current session
capability to choose a route. Keep tested-version inventories,
requalification, mismatch notices and minimum versions outside
v0.0.2. Consider a minimum version only after confirming a concrete
incompatibility.

Keep `azami-agent-runtime`, `azami-message`, and `azami-i18n`
independent of each other and of Formation and Herdr. The Worker
composes the runtime definition and delivery APIs with settings from
the planned `packages/config` (`azami-config`) and server access
through `packages/client` (`azami-client`). These are direct Worker
dependencies supplied by the v0.0.2 configuration and client work. Neither
`azami-message` nor `azami-agent-runtime` depends on the configuration
or server client package. The Herdr provider exposes observations
through the public plugin contract, and the Worker reports normalized
snapshots and updates under `connect-workers-to-server`. Observations
are independent of submission authorization and Receipt evidence.
Record these dependencies in ADR 0002 and enforce them with the
workspace checker during implementation.

## Reusable handoff interface

The public Rust interface takes a caller-defined correlation key and
destination. Submission takes text and a deadline. Evidence lookup takes
the same key and a deadline without accepting text. The Worker maps host
outcomes to confirmed handoff, proven non-submission, or uncertainty
before choosing its disposition. The host contract owns input and session
guards. The caller owns authorization, persistence, and retry policy.

The interface exercise uses a mailbox fixture with independent keys and
verbatim text. Dependency checks cover the Worker edge and keep the
message crate free of workspace dependencies. The Worker exercises both
bundled native route definitions separately. The v0.0.2 Worker route
selector defers when neither native route can submit. Herdr text
submission is deferred to a later release. This work introduces no live
transport or latency result.

## v0.0.2 scope

- Implement the Claude Code socket and Codex native queue in the
  Worker-side adapters. Use the built-in runtime definitions from the
  AgentDefinition change and observe live versions and availability
  through the adapters. Install Claude Code and Codex acceptance hooks
  with `azami install hooks`. Append a framed correlation token after
  the verbatim body and use the CLI to report the token, Delivery ID
  and observed session ID to the local Worker. The Worker reports
  verified evidence to the server under the Receipt contract.
  Keep `turn_started` unknown until matching hook evidence exists.
- Store guidance keys and named arguments in the Delivery record.
  Use the Run-start communication tag from `establish-formation-run-lifecycle`
  and the catalog and Worker renderer from `add-localized-messages`
  to prepend applicable guidance before the submitted text. Defer
  before input if the renderer rejects the stored key or arguments.
  Expose the typed result in the Formation CLI's status or inbox.
- Verify each native path, visible deferral when no route can hand off,
  a stale or busy target, known pre-write rejection, reconnect after
  handoff, and a timeout after possible input. Verify that receipt
  retries preserve identity, that reconciliation never submits input,
  and that mismatched evidence cannot upgrade the Delivery. Keep the
  Message body out of delivery diagnostics.
- Defer guarded Herdr text handoff, quota notices, additional native connectors, forced wakeups,
  app-server bridge ownership, autonomous transport switching,
  remote store sync, and history export or import.

A direct Herdr call in the Worker would require less code for the
first path. A small generic contract gives external plugins and other
features a way to reuse handoff and observation. A network messaging
service and a second local store add durability and routing
responsibilities that the server already owns.
