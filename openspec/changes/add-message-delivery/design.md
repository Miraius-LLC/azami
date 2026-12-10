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

Use [the public host services](../extend-plugin-host-services/design.md)
for conditional submission and [the Worker connection](../connect-workers-to-server/design.md)
for observation and receipt reporting. The [Run lifecycle](../extend-run-lifecycle/design.md)
owns the one-host release acceptance Run. The
[Formation picker](../add-herdr-formation-picker/design.md) and
[Formation CLI](../expose-formation-cli/design.md) read server state and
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
Use the verified Herdr route under the fallback rules when the native
capability is absent or cannot be verified before submission.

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
[ADR 0002](../../../docs/adr/0002-layout-and-boundaries.md#workspace-dependency-rules)
during implementation.

### Keep delivery and presentation separate

The sibling `add-localized-messages` change puts locale-independent
message keys and named scalar values in `packages/i18n` (`azami-i18n`).
It also owns locale selection, catalog validation, and formatting.
`azami-message` handles text handoff and evidence. The Worker depends
on `azami-i18n` for guidance rendering. Keep Formation and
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
`artifact` as language tags such as `ja` and `en`. Its format and
resolution belong to `add-shared-config`. Users of the same repository
can use different presentation languages through their personal
settings. `extend-run-lifecycle` defines the Run events, the stored
Run-start communication tag, and lifecycle actor provenance. The
Delivery record stores the message key and named arguments for
Azami-authored Member guidance. Any new Delivery event type starts
at `schema_version: 1`. Read the communication tag from the existing
Run. `add-localized-messages` owns the `azami-i18n` catalog and Worker
rendering. API error facts, Receipts, and operational logs remain
locale-independent.

The localization contract defines the English rendering fallback for a
missing or unsupported recorded tag. If resolution of the guidance key
or named arguments fails, record a typed deferral before any input.
The stored body and guidance remain available for a compatible Worker
or corrected input under the normal Delivery retry rules.

Compose the outbound text in order: rendered shared guidance if
applicable, the submitted body verbatim, then a separately framed
correlation token. Preserve the body and its line endings as supplied.
Treat the token as transport metadata and leave it out of the stored
Message body. Use the same envelope on all three routes.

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
status. The coordinator also has a durable notice in their inbox. The Worker
entry point currently defers because no native input adapter is connected
there. No Receipt follows from a deferral.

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

Herdr 0.9.5's bundled API schema (version 1, inspected with
`herdr api schema --json`) gives `agent.prompt` a `target`, `text`,
and optional `wait`. The `pane.send_input`, `pane.send_text`, and
`pane.send_keys` requests take a `pane_id`. None declares an
expected-session precondition. This is a schema observation. Live
submission was outside the research scope.

Herdr text handoff depends on an upstream Herdr API addition. The host
must enforce the expected-session precondition through the entire
submission, including any submit action. A host that lacks this
capability leaves the Delivery pending. A mismatch at submission
rejects the input. An ambiguous response after possible input leaves
the outcome uncertain and triggers reconciliation without resending.

Record the route, typed reason and outcome of deferral or uncertainty
in the existing ledger. When no route can hand off, record a durable
notice for the coordinator. CLI `azami status` reads the Run projection
and `azami inbox` reads authorized notices and Messages in bounded
pages. Those views render typed reasons using the viewer's display
language. A pushed notification can supplement the durable notice.

The server records `sent`. The Worker reports `received` when it
verifies handoff to the target pane, as with an acknowledged Herdr
submission to a verified pane. Only a matching agent-side hook
establishes `turn_started`. A socket write, EOF, queue insertion,
screen read, or activity transition provides supporting evidence. A
native hook receipt establishes agent input acceptance independently
of any pane handoff.

Use the existing `HAND_OFF` and `RECONCILE` offer actions and the
stable Delivery ID. Reconciliation is read-only with respect to agent
input. On any repeated `HAND_OFF`, treat earlier input without a
confirmed outcome as possibly submitted. An absent `received` Receipt
or a repeated server offer does not establish non-submission. Use
the existing server Delivery state and available provider evidence to
confirm non-submission before another handoff. After a crash with no
such evidence, reconcile and retain uncertainty. Retry the receipt
RPC with the original command ID for an already observed Receipt.

### Install hooks that can report input acceptance

Provide `azami install hooks` to install the Claude Code and Codex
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

Proposed ADR 0004 resolution for implementation: Claude Code and Codex
acceptance hooks provide `turn_started` evidence through the local CLI
and Worker. After reconnect, compare the original Delivery, session ID,
and digest. Retry an already observed Receipt with the original command
identity.

### Report quota rejections after v0.0.2

An adapter can report a quota rejection when the runtime explicitly
rejects a request and the evidence matches the current session binding.
A timeout, silence, or account-level usage reading leaves the reason
unknown by itself. Account usage may accompany an established rejection as advisory
context. The Worker forwards a typed reason and its provenance to the
existing ledger-backed status or inbox for an authorized recipient.
The server records the Member's quota block and includes the provider's
resume-time display text and an absolute timestamp when resolvable.
Any Delivery carrying the notice is supplemental. Keep credentials
and provider response bodies out of the notice. A quota notice records
a runtime rejection independently of any Delivery Receipt or authorization
to resubmit. Account handling stays with the user and agent runtime.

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
stages and the number of submissions to each transport. Check
session-bound quota evidence separately when implementing quota notices after v0.0.2. Use real sessions for the
Claude Code and Codex happy paths and retained evidence after
reconnect. For the one-host v0.0.2 acceptance Run, demonstrate both
native routes across a server restart, using recoverable evidence to
verify one submission per Delivery. Also demonstrate visible deferral
and a durable coordinator notice when no guaranteed route is available.
Propose the expected-session precondition upstream. Exercise the
guarded Herdr success path after v0.0.2 when a host implements it.

Measure latency from the normal server and Worker entry points.
Measure Worker-local offer-to-adapter-result with a monotonic clock.
From one server clock, measure dispatch acceptance to persisted
`received` and to persisted `turn_started` separately where each
Receipt can be established. Keep queue insertion and hook-confirmed
acceptance distinct. Count timeouts and missing Receipts separately
from successful latency samples. Never subtract timestamps from
different machines.

Use a fixed text fixture, one in-flight Delivery, and the same
server, Node, runtime configuration and initialized session state
for comparable runs. Measure idle and busy sessions separately where
the route supports both. Record the exact binaries, fixture digest,
environment, warm-up and sample count. Report milliseconds, p50, p95
and p99 with their sample counts and variability. Run an A/A baseline
before attributing latency changes and compare only the same evidenced
stage under equivalent conditions. Use these provisional p95 engineering targets for an idle, warm local
session. They are initial budgets pending a measured baseline.

| Route | Worker offer to adapter result | Server dispatch to evidenced Receipt |
| --- | ---: | ---: |
| Claude Code native | 250 ms | 2 s to `turn_started` |
| Codex native queue | 250 ms | 2 s to `turn_started` |
| Herdr guarded input | 750 ms | 2 s to `received` and 3 s to `turn_started` where the hook is available |

Run deterministic evidence and submission-count tests in CI. Measure
the wall-clock budgets on a controlled host with real sessions and
record misses. Busy sessions, unsupported routes and missing Receipts
are reported separately. The timing numbers are advisory and do not
gate shared CI.

For the Phase 1 acceptance in ADR 0007, verify supported Receipt
stages separately. Each native route must show `sent` and matching
hook evidence for `turn_started`. Require `received` only where the
Worker can prove pane handoff. In restart trials, complete delivery
once when prior evidence proves that input did not occur, or reconcile
an already observed handoff without sending again. With possible input
and no conclusive evidence, preserve the Delivery and its unknown
outcome without submitting again.

At implementation, save the method, omissions, results, and evidence
under `docs/experiments/messaging/` following the
[experiment guide](../../../docs/experiments/README.md#experiment-record)
and link the result from the decision record.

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
