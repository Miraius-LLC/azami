# Design

## Context

The server owns Run state and dispatches Deliveries over the Worker
stream. [ADR 0004](../../../../docs/adr/0004-delivery-and-state.md#worker-and-delivery)
and the [Worker protocol](../../../../packages/protocol/proto/azami/v1/formation.proto)
already distinguish dispatch acceptance, pane handoff, and agent input
acceptance. The
[research record](../../../../docs/experiments/decisions/worker-message-delivery.md)
compares the evidence available from native and terminal transports.

## Goals / Non-Goals

**Goals**

- Deliver a text Message to an existing, identified agent session.
- Use one reusable handoff API and a small runtime descriptor to support
  Claude Code native session input and the Codex native queue.
- Preserve evidenced stages and reconcile interrupted Deliveries.

**Non-Goals**

A second message store, a file watcher, an A2A task model, remote store
sync, history export or import, forced wakeups,
credential storage, account switching, and additional native runtimes.

## Decisions

### Apply on the v0.0.2 dependency base

Use the renamed public plugin contract `packages/plugin`
(`azami-plugin`) after its v0.0.1 migration from `packages/plugin-api`.
The Herdr provider keeps one workspace dependency on that public
contract across the rename. The separate v0.0.2 configuration and
server-client work supplies `packages/config` (`azami-config`) and
`packages/client` (`azami-client`). Implementation requires those
packages on the base. The Worker can depend directly on both alongside
`azami-message` and `azami-agent-runtime`. Record the corresponding
allowed edges in ADR 0002 and the workspace checker during
implementation.

Use [the public host services](../2026-12-27-extend-plugin-host-services/design.md)
for conditional submission and [the Worker connection](../2026-12-25-connect-workers-to-server/design.md)
for observation and receipt reporting. The [Run lifecycle](../2026-12-24-establish-formation-run-lifecycle/design.md)
owns the one-host release acceptance Run. The
[Formation picker](../2026-12-21-add-herdr-formation-picker/design.md) and
[Formation CLI](../2026-12-24-expose-formation-cli/design.md) read server state and
leave handoffs to the Worker.

### Keep generic packages at the Worker boundary

`packages/message` (`azami-message`) exposes a versioned public Rust
API for one bounded text handoff and read-only evidence lookup. The
caller supplies a correlation key, an opaque destination, the text and
a deadline. The adapter returns generic evidence and distinguishes
confirmed handoff, proven non-submission and uncertainty. Evidence
includes its source and an observation time when available. Worker code
maps the Formation Delivery and verified target into these inputs and
maps the outcome back into the Worker Receipt RPC. Endpoints and
runtime-specific I/O stay in the adapters.

Use the public `AgentDefinition` and runtime IDs supplied by the
AgentDefinition change in `azami-agent-runtime`. That change owns the
catalog of runtime definitions, its format, and validation.

Users install and update their agent CLIs. Record an installed version,
when observed from the bound session or its associated executable, as a
diagnostic fact. Keep support lists of tested CLI versions, version
requalification, and version mismatch notices outside this change.

Check native capability at handoff time for the verified session. A
version string alone cannot establish availability or authorize input.
Defer without submitting when the live session cannot be verified or
no native route can hand off.

Keep both packages independent of each other and free of workspace
dependencies. The Worker composes their APIs and owns route selection.
It takes application settings from `azami-config` and calls the
central API through `azami-client`. Neither reusable package depends on
either application-facing package. Runtime TOML describes built-ins
within the runtime crate. Application configuration loading belongs in
`azami-config`, and the server connection stays in `azami-client`.
Wrap
Herdr through the public plugin contract, with Herdr I/O staying in the
bundled provider. Keep the provider's workspace edges limited to
`packages/plugin` (`azami-plugin`). External callers can implement the handoff
interface for other uses. Add the narrow allowed Worker edges and
dependency checks, and record the boundary in
[ADR 0002](../../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
during implementation.

### Keep delivery and presentation separate

The sibling `add-localized-messages` change puts locale-independent
message keys and named scalar values in `packages/i18n` (`azami-i18n`).
It also owns locale selection, catalog validation, and formatting.
`azami-message` handles text handoff and evidence. The Worker depends
on `azami-i18n` for its embedded guidance catalog. Keep Formation and
Herdr types, Role wording, and display rendering in their callers.
The reusable APIs do not depend on either `domain/formation` or
`plugins/herdr`.

Preserve the CLI-based renderer in `add-herdr-formation-picker`. Keep
Role names and canonical runtime product names unchanged. Use three
independent language choices:

| Language | Owner | Applies to |
| --- | --- | --- |
| Presentation | Each user | Azami-authored text in CLI, picker, and Web UI. Use the shared precedence of `--lang`, `AZAMI_LANG`, `lang` in the user's `~/.config/azami/config.toml`, OS or browser preference, then English, using the inputs available to that surface. |
| Communication | `[language].communication` in the repository's `azami.toml` | Agent Messages, Assignment bodies, and reports. |
| Deliverables | `[language].artifact` in the repository's `azami.toml` | Code, comments, documentation, and commit messages. |

The repository's `[language]` table contains `communication` and
`artifact` language tags. Shared configuration owns their schema and
resolution. Presentation is personal. API error facts, Receipts, and
operational logs remain locale-independent.

Use the same native envelope on both routes: the submitted body verbatim,
including its line endings, followed by a separately framed correlation
token. The token is transport metadata outside the stored Message body.
The [workflow localization follow-up](../2026-12-28-localize-formation-workflow/tasks.md)
tracks persisted Member guidance, Run tag usage, and safe rendering before
input. All new Delivery event types start at `schema_version: 1`.

### Issue and offer an Assignment Delivery

Commit the Assignment, its Delivery registration, and the dispatch decision
in one ledger command. The registration keeps the verified Node, pane, and
expected session. While checking the assignee's seat, reserve capacity in the
current generation's `SubscribeDeliveries` stream when both sides support
`worker.delivery-offers`. Store that generation in `delivery_offer_reserved`
at schema version 1. After commit, confirm the reserved generation and live
binding revision before releasing the offer. Within the same live generation,
a known binding change or loss of observations defers the offer before
sending. If the Worker cannot
accept the offer, save the pre-input deferral inside the same command. If
observations are unavailable before reservation, record that reason. Use
the binding-change reason when the current observations show a mismatch.
A command retry reads its committed result. If dispatch is interrupted and
the outcome is unknown, keep the Delivery pending for reconciliation. Until
a receipt or deferral is recorded, Run status shows the pending count and
latest Delivery to the owning Operator and current coordinator. The
coordinator inbox shows a typed notice for each pending reservation. The
notice carries no Receipt.

When the Worker has no eligible native adapter before input, it reports a
typed pre-input deferral for the same Delivery from the reserved generation.
The ledger records `delivery_deferred` at schema version 1. A Worker deferral
uses an internal Event ID derived from the Delivery ID. A retry on the same
Node with the same reason returns the existing Event ID. A server that
cannot offer to the current Worker records its own pre-input reason. The owning
Operator and current coordinator can read the deferred count and latest reason in Run
status. The coordinator also has a durable notice in their inbox. A
verified native route waits for the durable Bind acknowledgment and
one-time input admission before calling its adapter. An offer with no
eligible native route is deferred without submitting input. No Receipt
follows from a deferral.

### Resolve settings and select adapters by capability

Resolve delivery settings through `azami-config`. The Worker passes
the resolved handoff deadline to the adapter and applies server
deployment policy when choosing a route. It evaluates
`AgentDefinition.native_routes` in declared order and maps each typed
candidate to its adapter through one registration table. A verified
adapter reports live availability for the bound session. Added runtime support extends the definitions and
adapter registration without adding runtime-name branches to the
shared Message handoff or Receipt mapping.

### Select one eligible path and record its evidence

Use the [route selection contract](specs/message-delivery/spec.md#requirement-select-a-verified-handoff-route)
to select a route. In v0.0.2, wire the Worker with native adapters and
leave the Herdr text adapter unwired, even when the deployment setting
allows it. The public host service remains available for later guarded
text handoff. Keep an ambiguous submission on its original path for
evidence lookup.

Use the Worker connection's generation-scoped observations for the
server projection. Stale observations and pane binding revisions do
not establish a Receipt or authorize submission. Recheck the intended
session at handoff. The public host service receives an opaque expected
session binding, target, text and deadline and enforces the binding
when sending.

The [guarded Herdr text follow-up](../2026-12-27-deliver-guarded-herdr-text/tasks.md)
tracks host support and evidence for that route.

Record the route, typed reason and outcome of deferral or uncertainty
in the existing ledger. When no route can hand off, record a durable
notice for the coordinator. CLI `azami run status` reads the Run projection
and `azami inbox` reads authorized notices and Messages in bounded
pages. Those views render typed reasons using the viewer's display
language. A pushed notification can supplement the durable notice.

The server records `sent`. The Worker reports `received` when it
verifies handoff to the target pane. Only a matching agent-side hook
establishes `turn_started`. A socket write, EOF, queue insertion,
screen read, or activity transition provides supporting evidence. A
native hook receipt establishes agent input acceptance independently
of any pane handoff.

For both native routes, the Worker prepends a compact header with the Run,
recipient Member, and Assignment IDs from the Delivery offer and a
shell-quoted result Report command that reads its body from standard input.
It uses its CLI presentation language (`--lang`, `AZAMI_LANG`, user config,
OS locale, then English). Keep the coordinator's body byte-for-byte after
that header. The server continues to store the unadorned body. The trailing
Delivery frame and digest of its correlation token do not depend on the
header or the body, so existing bindings and Receipts remain valid.
Include an `azami inbox` command for the same Run and Member to find the
Assignment's allowed paths and acceptance criteria. Keep these conditions
in the Ledger-backed inbox so their length does not enlarge native input.

Save the resolved local Worker socket in the installed Codex handler.
Codex may launch the hook from its App Server with a different runtime
directory from the pane and Worker. An installed handler uses its recorded
endpoint, even when the App Server has no runtime directory. A change of
Worker runtime directory calls for reinstalling the hook. The recorded
arguments hold only local paths. The existing same-user and correlation
checks remain required. If forwarding fails or the Worker does not
acknowledge it, retain the latest bounded local failure diagnostic and
allow the prompt to proceed.

Use the existing `HAND_OFF` and `RECONCILE` offer actions and the
stable Delivery ID. Reconciliation is read-only with respect to agent
input. On any repeated `HAND_OFF`, treat earlier input without a
confirmed outcome as possibly submitted. An absent `received` Receipt
or a repeated server offer does not establish non-submission. Use
the existing server Delivery state and available provider evidence to
confirm non-submission before another handoff. After a crash with no
such evidence, reconcile and retain uncertainty. Retry the receipt
RPC with the original command ID for an already observed Receipt.

### Queue Codex input through the bound App Server in v0.0.3

Implement this route after the v0.0.2 tag. The Worker connects to the
App Server that owns the verified Codex Thread. Use WebSocket over a
local Unix socket owned by the same OS user as the Worker. Resolve the
endpoint from the trusted launch or observation context. Verify the
protected socket (including the resolved target of any daemon alias)
and its parent ownership and permissions, the connected peer's UID, and the endpoint's relationship to the target session.
Recheck the binding at handoff and use the native Thread UUID. An
embedded or stdio-only session without a verified shared endpoint is
ineligible. The user can run a shared server with `codex app-server
daemon start` or manage one with `codex app-server --listen unix://`.
The Worker does not start a second server, resume an unloaded Thread,
or use a TCP endpoint for this route.
See the pinned [daemon lifecycle][codex-daemon] and
[Unix transport][codex-unix]. The [App Server documentation][codex-protocol]
describes the general transport and initialization protocol.

Send `initialize` with `capabilities.experimentalApi: true`, followed
by `initialized`. Verify the live App Server's compatibility and keep the existing
durable Bind and one-time input admission. Before `thread/queue/add`,
check that the bound UUID is loaded on that server using
`thread/loaded/list`. Defer without input if it is absent or the check
cannot establish that it is loaded. The [pinned protocol][codex-loaded]
defines this read-only call. Set `threadId` to the bound UUID, `input` to one
text item holding the existing native envelope, and
`clientUserMessageId` to an opaque ID stable for the Delivery. The
request ID correlates the RPC response. The returned
`queuedSubmission.id` identifies the queue entry. Validate the
response and its echoed `clientUserMessageId` before retaining queue
insertion evidence. Keep the Message body and correlation token out
of process arguments, environment variables, and diagnostics. The
existing hook still matches the framed token and native session to
the durable Bind. Queue insertion establishes neither `received`
nor `turn_started`. See the pinned [queue request][codex-queue] and
[hook payload][codex-hook].

Defer before input when the endpoint, session binding, or running
server compatibility cannot be verified. A rejection is definitive
non-submission only when it proves no input was inserted. Once the
request could have been sent, use only read-side reconciliation for
an uncertain result. A matching `thread/queue/list` entry is evidence
of insertion. A missing entry can mean it was consumed. A matching
hook Receipt establishes turn start under the existing rules.
`clientUserMessageId` does not deduplicate queue insertions. Keep an
uncertain Delivery unconfirmed and never resubmit it on that
evidence. Defer an unavailable or incompatible route without
falling back to the v0.0.2 argument-based delivery.
The load check and queue insertion are separate operations. If the
Thread unloads between them, Codex can still insert the input into its
persistent queue and run it on a later resume. Keep discovery of such
an entry read-only. Whether cancellation of the original queue entry
is allowed remains an open design question. See the pinned
[queue processor][codex-queue-processor] and [queue storage][codex-queue-storage].

Codex marks the queue RPCs and managed daemon lifecycle experimental.
These surfaces carry no upstream cross-version compatibility promise.
Use 0.175.0 as the initial compatibility target and keep the adapter
isolated at the Worker boundary. Gate later versions on contract tests
for endpoint identity, initialization, request and response shape,
reconciliation after a lost response, and exactly one input submission
with a matching hook Receipt in a real attached TUI. Check the running
App Server version reported in the initialize response's `userAgent`
and validate the response shape. An unknown installed CLI version
can coexist with a verified server contract. Unknown App Server
versions and incompatible responses do not authorize a new submission. See the pinned [experimental RPC markers][codex-experimental].

[codex-protocol]: https://developers.openai.com/codex/app-server/
[codex-daemon]: https://github.com/openai/codex/blob/rust-v0.175.0/codex-rs/app-server-daemon/README.md#L1-L46
[codex-unix]: https://github.com/openai/codex/blob/rust-v0.175.0/codex-rs/app-server-transport/src/transport/unix_socket.rs#L69-L145
[codex-queue]: https://github.com/openai/codex/blob/rust-v0.175.0/codex-rs/tui/src/session_queue_commands.rs#L98-L143
[codex-loaded]: https://github.com/openai/codex/blob/rust-v0.175.0/codex-rs/app-server-protocol/src/protocol/common.rs
[codex-hook]: https://github.com/openai/codex/blob/rust-v0.175.0/codex-rs/hooks/src/events/user_prompt_submit.rs#L82-L94
[codex-queue-processor]: https://github.com/openai/codex/blob/rust-v0.175.0/codex-rs/app-server/src/request_processors/thread_queue_processor.rs#L80-L142
[codex-queue-storage]: https://github.com/openai/codex/blob/rust-v0.175.0/codex-rs/state/src/runtime/queued_items.rs#L79-L106
[codex-experimental]: https://github.com/openai/codex/blob/rust-v0.175.0/codex-rs/app-server-protocol/src/protocol/common.rs#L675-L685

### Install hooks that can report input acceptance

Provide `azami hooks install` to install the Claude Code and Codex
input-acceptance hooks while preserving unrelated hook configuration.
When the agent accepts the input, the hook invokes the Azami CLI.
The CLI forwards only the Delivery ID, the session ID from the hook
event, and the framed token over the local Worker's Unix socket. The
Worker verifies that the socket peer has the same operating system UID,
computes the token digest, and sends `RecordDeliveryReceipt` using its
Worker credential with `agent_hook` provenance. The hook runs without a
Member credential. The server checks the reported session and digest
against the persisted Delivery binding before recording acceptance.

Extend the Worker protocol additively and gate the extension on
negotiated support under `connect-workers-to-server`. Use a distinct, idempotent
Worker request to store the Delivery ID, session ID, and token digest
before handoff. Wait for durable acknowledgment before supplying input.
Extend `RecordDeliveryReceiptRequest` with optional hook evidence
containing the observed session ID and token digest. Preserve the
existing Receipt fields and stage values. Require the new evidence for
`turn_started` and compare the complete binding on the server. Keep
`received` available to existing Worker evidence. Keep plaintext
tokens out of the ledger, server requests, and diagnostics.

The server pairs the opaque destination binding with the provider-verified
native session ID for a new Bind. Match the latter and the digest against
hook evidence for the original Delivery. Old bindings remain readable
without authorizing new input or hook Receipts. After reconnect, retry an
already observed Receipt with its original command identity. See
[ADR 0004](../../../../docs/adr/0004-delivery-and-state.md#native-hook-receipts).

### Retain the central API for agent-facing tools

After v0.0.2, Formation's `azami_send` and `azami_inbox` MCP tools use the same
central client intents as the CLI. The send result includes Message
identity and the recorded Delivery outcome for that command. The
server authorizes Run recipients and persists Message content through
the existing ledger boundary. Agent-facing send and inbox operations
use Member credentials from `connect-workers-to-server`. Hook Receipts
use the local Worker path described above. Operator and Member
terminology follows the `CONTEXT.md` update in the ADR 0008 change.
MCP enables an agent to send or read without taking over the Worker
or opening a native session directly.

## Verification plan

Use deterministic adapter fixtures to cover first handoff, pre-write
rejection and visible deferral, a stale target, an ambiguous timeout,
and repeated offers after restart. Assert both the observable Receipt
stages and the number of submissions to each transport. Use real sessions
for the Claude Code and Codex happy paths and retained evidence after
reconnect. For the one-host v0.0.2 acceptance Run, demonstrate both
native routes across a server restart, using recoverable evidence to
verify one submission per Delivery. Also demonstrate visible deferral
and a durable coordinator notice when no guaranteed route is available.
Collect available stage timestamps in the live acceptance record. Keep
deterministic evidence and submission-count tests in CI. Controlled
comparisons and advisory budgets moved to
[Formation workflow measurements](../2026-12-28-measure-formation-workflow/tasks.md#2-measure-native-delivery).

For the Phase 1 acceptance in ADR 0007, verify supported Receipt
stages separately. Each native route must show `sent` and matching
hook evidence for `turn_started`. Require `received` only where the
Worker can prove pane handoff. In restart trials, complete delivery
once when prior evidence proves that input did not occur, or reconcile
an already observed handoff without sending again. With possible input
and no conclusive evidence, preserve the Delivery and its unknown
outcome without submitting again.

Keep route and recovery evidence with the
[shared single-host acceptance record](../../../../docs/experiments/formation/single-host-acceptance.md#assign-observe-delivery-and-report).
The measurement follow-up owns the controlled performance records.

## Risks / Trade-offs

- Native endpoint support varies by runtime, version, and session. An
  unsupported or unverifiable endpoint leaves the Delivery visibly
  deferred when no native route can hand off.
- A Worker can lose evidence after sending input. Ledger idempotency
  does not make local input exactly-once. A read-only reconciliation can
  preserve evidence when present and expose uncertainty otherwise.
- A direct Herdr call would require fewer initial interfaces. A single
  generic port supports native routes and later host adapters without
  expanding the public plugin contract to include Formation-specific types.
