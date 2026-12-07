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

The sibling `add-localized-messages` and `add-herdr-formation-picker`
drafts define the presentation boundary below. Verify their public
names and interfaces against the integrated base before implementation.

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

`packages/agent-runtime` (`azami-agent-runtime`) exposes
`AgentDefinition` and `AgentRuntimeId`. An agent runtime is the program
hosting a session. Member, Worker, and Node retain their Formation
meanings. Embed two versioned TOML definitions in the crate.

| Field | Type and meaning |
| --- | --- |
| `version` | Required integer. Version `1` identifies the definition format. |
| `id` | Required stable lowercase kebab-case identifier. |
| `display_name` | Required nonblank canonical product name. |
| `native_delivery` | Optional typed route candidate. Omission advertises no native route. |

The Claude Code definition uses `claude-code`, `Claude Code`, and
`session-socket`. The Codex definition uses `codex`, `Codex`, and
`session-queue`. Read and validate the format version before decoding
the v1 fields. Reject unknown keys and unknown route values in v1 and
test that the bundled IDs are unique. Keep file discovery and user
overrides outside this release.

Model and effort choices belong to the Role or Member, and a future
Formation format can let a Role specify a model optionally. The only
model-related capability a future `AgentDefinition` format needs is
whether the runtime accepts an explicit model choice.

Users install and update their agent CLIs. Record an installed version,
when observed from the bound session or its associated executable, as a
diagnostic fact. Keep support lists of tested CLI versions, version
requalification, and version mismatch notices outside this change.
Keep the v1 definition to its four fields. Consider a minimum version
in a future definition only after confirming a concrete incompatibility.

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
settings. At Run start, the server records the resolved communication
tag. For Azami-authored Member guidance, the ledger stores a message key
and named arguments. The Worker renders that guidance through
`azami-i18n` using the recorded Run tag. Later configuration changes
leave existing Runs on their recorded communication tag. The server
keeps API error facts, Receipts, and operational logs locale-independent.

Compose the outbound text in order: rendered shared guidance if
applicable, the submitted body verbatim, then a separately framed
correlation token. Preserve the body and its line endings as supplied.
Treat the token as transport metadata and leave it out of the stored
Message body. Use the same envelope on all three routes.

### Resolve settings and select adapters by capability

Resolve configurable delivery settings, including the deadline, once
through `azami-config` at Worker startup. Pass validated settings to
the adapters. Keep built-in route candidates in `AgentDefinition`.
The Worker maps each typed candidate to an adapter through one
registration table. The adapter reports live availability for the
bound session. Added runtime support extends the definitions and
adapter registration without adding runtime-name branches to the
shared Message handoff or Receipt mapping.

### Select one eligible path and record its evidence

Use verified native session input for Claude Code and the verified
native queue for Codex. Use Herdr when the same eligible destination is
verified and the native path is unavailable or can prove it submitted
no input. Consider that fallback in the same handoff, under server
policy. Keep an ambiguous submission on its original path for evidence
lookup. Recheck the destination binding before acting on an earlier
offer or before falling back.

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

Record deferred and uncertain Delivery outcomes in the existing
ledger so the coordinator can read them in status or inbox even when
transport is unavailable. Any pushed notification supplements that
record.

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
When accepting the delivered input, the hook extracts the token from
the envelope and invokes the Azami CLI with the Delivery ID and the
session ID from the hook event. The CLI sends these values and the token
using the existing Receipt path. Bind the token to one Delivery and its
intended session. Verify authorization and the original binding before
accepting the Receipt. A token alone grants no authorization. Ignore
tokens embedded in the submitted body by parsing only the envelope's
dedicated trailing frame. Keep tokens out of logs and reuse the Receipt
command identity on retry.

Proposed ADR 0004 resolution for implementation: Claude Code and Codex
acceptance hooks provide `turn_started` through the CLI. After
reconnect, use the original Delivery, session binding, and correlation
token to match later hook evidence and the original command identity
to retry an already observed Receipt.

### Report quota rejections from the affected session

An adapter can report a quota rejection when the runtime explicitly
rejects a request and the evidence matches the current session binding.
A timeout, silence, or account-level usage reading leaves the reason
unknown by itself. Account usage may accompany an established rejection as advisory
context. The Worker forwards a typed reason and its provenance to the
existing ledger-backed status or inbox for an authorized recipient.
Any Delivery carrying the notice is supplemental. Keep credentials
and provider response bodies out of the notice. A quota notice records
a runtime rejection independently of any Delivery Receipt or authorization
to resubmit. Account handling stays with the user and agent runtime.

### Retain the central API for agent-facing tools

`azami_send` and `azami_inbox` in `define-mcp-tools` use the same
central client intents as the CLI. The send result includes Message
identity and the recorded Delivery outcome for that command. The
server authorizes Run recipients and persists Message content through
the existing ledger boundary. Agent Members use short-lived Member
tokens issued by the local Worker after verifying the pane and session
binding. An operator uses their own client credentials via CLI or
picker. Seating, Run start, and Run end accept either the operator
who owns the Run or the current coordinator Member and record the
acting identity in the event. The Formation model defines those roles
and owns those operations. MCP enables an agent to send or read
without taking over the Worker or opening a native session directly.

## Verification plan

Use deterministic adapter fixtures to cover first handoff, pre-write
rejection and Herdr fallback, a stale target, an ambiguous timeout,
and repeated offers after restart. Assert both the observable Receipt
stages and the number of submissions to each transport. Check
session-bound quota evidence separately. Use real sessions for the
Claude Code and Codex happy paths and retained evidence after
reconnect. Release acceptance requires both native routes and visible
ledger-backed deferral for hosts without the Herdr precondition.
Propose the expected-session precondition upstream. Exercise the
guarded Herdr success path when a host implements it. That external
capability is optional for v0.0.2 acceptance.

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
