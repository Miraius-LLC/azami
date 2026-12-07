+++
date = "2026-12-07"
area = "Architecture"
title = "Deliver Messages through a Worker-side adapter"
status = "In progress"
experiment = "Inspect the Worker, Delivery protocol, local agent messaging approaches, and Herdr's documented prompt behavior at azami snapshot b3e674d."
result = "Herdr can establish pane handoff. Socket writes and queue insertion provide different evidence from agent input acceptance. Performance: not measured."
reason = "A small Worker-side boundary can reuse the server's Delivery and Receipt contracts while keeping agent-specific transport details local to the Node."
+++

# Deliver Messages through a Worker-side adapter

For v0.0.2, add a small `packages/message` crate (`azami-message`,
imported as `azami_message`) for the Worker side of a text Delivery.
Ship the existing-pane Herdr path first. Give the Worker one adapter
boundary for handoff and evidence so a verified agent-native connector
can use the same path later. Keep Message identity, dispatch, history,
and retry authority in the central server. The name follows the
[repository naming convention](../../conventions/naming.md).

This recommendation is based on source and documentation inspection.
The repository baseline is `b3e674d061a68d920cd7d59db656b1ceaa7b6ee0`.
The Worker entry point is still a scaffold at this baseline. No live
agent session was launched, and no delivery or replay was executed.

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
  path and would require its own correlation and version validation.
  A native response counts as agent-side evidence only when its
  contract and correlation establish the required fact.
- **Herdr.** Agent-targeted prompt submission can establish that the
  Worker handed input to the intended pane. Successful input writes,
  screen text, and transitions to working are different observations.
  Herdr's wait observes agent lifecycle state and does not corroborate
  one specific turn. A timeout or stalled prompt can follow a completed
  write. Address a verified live agent in an existing pane and defer
  when the identity or readiness is unclear.
  [Herdr agent automation](https://herdr.dev/tui/docs/agent-automation/).

## Package boundary

1. The server authorizes the sender and recipient in the Run, records
   the Message and dispatch acceptance, and offers the existing
   Delivery on the Worker stream. In the
   [Formation vocabulary](../../../CONTEXT.md#delivery-and-state), the
   Message is the communication and the Delivery is its handoff.
   [ADR 0004](../../adr/0004-delivery-and-state.md#worker-and-delivery)
   defines the evidence for each stage.
2. The Worker binds the offered pane to the intended live Member
   session on its Node, uses `azami-message` for one bounded handoff or
   read-only reconciliation, and translates observed facts into the
   existing receipt RPC. The Worker owns the server connection. The
   crate handles adapter selection and the typed local outcome. It
   receives the Delivery ID, a verified target, and the text. It owns
   neither the protocol stream nor a second history store.
3. Reuse the public plugin boundary for any Herdr provider contract
   shared across crates. Keep Herdr I/O in the bundled provider and
   keep delivery policy in the Worker-side package. The Worker may
   depend on `azami-message`, and `azami-message` can use
   `packages/plugin-api` when needed for the provider contract. The
   Herdr provider continues to depend only on `packages/plugin-api`
   among workspace crates. Add the narrow new edge to the existing
   workspace checker when implementing. Keep the CLI, MCP, server,
   and Formation domain independent of the new crate.
   [ADR 0002](../../adr/0002-layout-and-boundaries.md#workspace-dependency-rules).

A single provider interface is enough. Its handoff operation takes
the verified target, Delivery ID, text and a deadline. Its observation
operation can inspect available evidence for an earlier Delivery
without submitting input. Return facts with a source and, where known,
an observation time. Keep native endpoints in the Worker and derive
availability from the validated agent session and supported adapter.
Keep transport selection out of user-supplied Message bodies.
Use the existing
[protocol Delivery and Receipt types](../../../packages/protocol/proto/azami/v1/formation.proto)
at the Worker boundary.

| Result | What the Worker can record or do |
| --- | --- |
| Server accepted for dispatch | The server records `sent`. An accepted send command can return before the Worker hands off the Message. |
| Verified pane handoff | The Worker reports `received` with Worker provenance. |
| Matching agent-side evidence | The Worker reports `turn_started` with agent-hook provenance. A UI observation can support diagnosis. |
| No handoff attempted | Preserve the reason, such as unsupported capability, a stale target, or a known rejection before input. Use Herdr only when the same target is verified, the selected policy allows it, and there is positive evidence that the first path produced no input. Otherwise defer under server policy. |
| Possible handoff or weak evidence | Retain uncertainty. An ambiguous timeout, native queue insertion alone, or a write to an unverified destination does not authorize another submission or a stronger Receipt. Reconcile without submitting again. |

The existing protocol separates `HAND_OFF` and `RECONCILE`. After a
disconnect, use the stable Delivery ID to correlate evidence and re-send
an already observed Receipt with the same command ID. If the Worker
crashes between input and receipt and there is no recoverable evidence,
leave that outcome unresolved. Server command idempotency deduplicates
ledger effects. It provides no guarantee of exactly-once agent input.
This first release should recover evidence already available through
the Worker and provider boundary while preserving uncertainty when it
cannot. Pane reuse or a replaced session invalidates the old binding.

The [MCP proposal](../../../openspec/changes/define-mcp-tools/specs/mcp-tools/spec.md)
makes `azami_send` a client of the same server intent as the CLI. It
returns Message identity and the Delivery outcome recorded for that
command. It does not acquire a worker-local endpoint or wait for a
native turn as a condition of success. Inbox and retained history use
server reads. Carry the submitted text unchanged through the delivery
boundary. Consistent with the localization design, the server returns
canonical error codes and structured arguments. Clients translate their
own presentation text. Receipts, IDs, and state codes are locale-independent.

## v0.0.2 scope

- Implement text handoff to an existing, verified Herdr agent. Return
  a Worker Receipt only for observed handoff. Accept a matching
  agent-side Receipt if one is available through the same boundary.
  An installation without an agent-side hook can reach `received` and
  leave `turn_started` unknown.
- Verify a single send, a stale or busy target, a known pre-write
  rejection, reconnect after a successful handoff, and a timeout
  after possible input. Verify that receipt retries preserve identity
  and that reconcile never submits input. Keep the Message body out of
  delivery diagnostics.
- Defer Claude Code and Codex native adapters, new hook installers,
  forced wakeups, app-server bridge ownership, automatic failover
  after ambiguous input, remote store sync, and history export or
  import. Add a native adapter when its supported session binding,
  evidence stage, and failure semantics can be verified against
  the same Worker contract.

A direct Herdr call in the Worker would ship the first path with less
code but would place target checks and receipt mapping next to
transport-specific calls. A network messaging service and a second
local store add durability and routing responsibilities that the
server already owns. The proposal limits the new package to the typed
boundary used by the first Herdr provider.
