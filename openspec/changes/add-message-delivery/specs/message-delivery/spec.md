# Message delivery

## Purpose

Hand off text to a verified agent session and report the evidence
available for each stage of a server-managed Delivery.

## ADDED Requirements

### Requirement: Expose a reusable handoff interface

`azami-message` SHALL expose a public Rust interface for a bounded
text handoff and read-only evidence lookup. It SHALL distinguish
confirmed handoff, proven non-submission, and uncertain submission.
It SHALL be usable independently of Formation, Herdr, localization,
application configuration and server access.

#### Scenario: Use the interface outside a Formation

- **WHEN** a caller supplies its own correlation key and destination through a supported adapter
- **THEN** it can hand off text and inspect the outcome without constructing a Run, Member, or Herdr pane type

### Requirement: Observe live runtime facts at the adapter

Adapters SHALL verify native route availability for the bound session
at handoff. They SHALL retain an observed CLI version only as a
diagnostic fact. Adapters use the AgentDefinition change's runtime
IDs and route candidates.

#### Scenario: Report a runtime with incomplete information

- **WHEN** the adapter recognizes Codex and cannot establish its version or native queue availability for this session
- **THEN** it retains the canonical runtime identity and represents the unverified facts as unknown
- **AND** the Worker uses only independently verified routes to that session

#### Scenario: Select native delivery with an unknown CLI version

- **WHEN** the adapter verifies the live session's native capability and cannot observe its installed CLI version
- **THEN** version uncertainty alone does not prevent use of that verified route

### Requirement: Select a verified handoff route

For `HAND_OFF`, the Worker SHALL support native input for Claude Code and
Codex. It SHALL check `AgentDefinition.native_routes` in declaration order
without sending input and select the first route verified for the live session.
Once admission is acknowledged, the Worker SHALL call only the selected
adapter, once.

#### Scenario: Use an applicable native route

- **WHEN** the target is an existing Claude Code or Codex session with verified native availability
- **THEN** the Worker uses that runtime's native route for the offered Delivery

#### Scenario: Use the guarded host route after a known native non-submission

- **WHEN** read-only checks find no eligible native route, Herdr text handoff is available after v0.0.2, and the host can guarantee submission to the same live session
- **THEN** the Worker may select the guarded Herdr route before admission if server deployment policy enables it
- **AND** the handoff stays associated with the same Delivery

#### Scenario: Defer an offer when the Worker is at capacity

- **WHEN** a Worker already holds its one next offer while processing a handoff
- **THEN** it records any additional handoff as deferred for Worker capacity without requesting input admission
- **AND** it keeps the current subscription and the held offer

#### Scenario: Record definitive non-submission after admission

- **WHEN** the selected adapter establishes that no input was sent
- **THEN** the Worker records a deferral against the original admission
- **AND** the coordinator can see the deferral and close the Assignment
- **AND** the Worker does not attempt another route for that Delivery

#### Scenario: Defer after an ambiguous submission

- **WHEN** a native attempt times out after input could have been submitted
- **THEN** the Worker records the uncertainty and leaves the missing Receipt unconfirmed
- **AND** it does not submit through Herdr or repeat the native input automatically

#### Scenario: Reject a replaced session

- **WHEN** the offered pane is now occupied by a different session
- **THEN** the Worker defers the Delivery without submitting its text to that pane

### Requirement: Bind Herdr submission to the intended session

After v0.0.2, the Herdr adapter SHALL send input only through a host-enforced
expected-session precondition covering text and submission, through
`extend-plugin-host-services`. When no native route can hand off and
the release or host cannot provide guarded text handoff, the Worker SHALL defer without input.
Worker observation reports SHALL NOT establish a Receipt or substitute
for the submission precondition.

#### Scenario: Reject replacement at submission

- **WHEN** the session changes before the host evaluates the submission precondition
- **THEN** the host rejects submission without sending text or submit keys to the replacement

#### Scenario: Defer when the host lacks the precondition

- **WHEN** no native route can hand off and either v0.0.2 is in use or the host lacks an expected-session precondition
- **THEN** the Worker leaves the Delivery pending without sending input

### Requirement: Expose handoff problems independently of transport

The Worker SHALL report the route, outcome, and typed reason for a
deferred or uncertain Delivery. The server SHALL record these facts in
the ledger and retain a durable notice for the coordinator if no route
can hand off. The CLI exposes the outcome through status or inbox
according to `expose-formation-cli`. A pushed notice MAY supplement
the durable notice.

#### Scenario: Report deferral when no notification transport is available

- **WHEN** the Herdr host cannot guard submission and a notice cannot be delivered
- **THEN** the coordinator can read the recorded route and reason through status or the durable notice in inbox

### Requirement: Record Receipt stages from matching evidence

The server SHALL record `sent` when it accepts the Message for
dispatch. The Worker SHALL report `received` only for a Worker-verified
handoff to the target pane. It SHALL report `turn_started` only from
an agent-side hook bound to that Delivery, input, and session. Each
Receipt SHALL retain its source. Unsupported stages remain unconfirmed.

#### Scenario: Observe Claude Code socket progress

- **WHEN** a Claude Code socket write completes without a matching agent-side submission receipt
- **THEN** the Worker retains the transport observation and leaves turn start unconfirmed

#### Scenario: Observe Codex queue insertion

- **WHEN** the Codex queue reports successful insertion without a matching acceptance signal
- **THEN** the Worker retains queue insertion evidence without recording pane handoff or turn start on that fact alone

#### Scenario: Receive a matching agent hook receipt

- **WHEN** an agent-side hook proves acceptance of the input for the original Delivery and bound session
- **THEN** the Worker reports `turn_started` with agent-hook provenance
- **AND** it leaves `received` unconfirmed unless the Worker independently verified pane handoff

#### Scenario: Observe an acceptance signal without a hook receipt

- **WHEN** a runtime or transport reports acceptance but no matching agent hook receipt is available
- **THEN** the Worker keeps the signal as supporting evidence without recording `turn_started`

#### Scenario: Observe Herdr handoff

- **WHEN** an eligible Herdr text route confirms input submission to the verified pane
- **THEN** the Worker reports `received` with Worker provenance
- **AND** a visible change or transition to working leaves `turn_started` unconfirmed without a matching agent hook receipt

### Requirement: Reconcile without repeating agent input

For a `RECONCILE` offer, the Worker SHALL look up matching evidence
without submitting input. It SHALL preserve command identity when
retrying a Receipt. On a repeated `HAND_OFF` for the same Delivery,
the Worker SHALL submit only if available evidence confirms no prior
submission occurred. A missing Receipt SHALL NOT count as that
evidence.

#### Scenario: Reconnect after a lost Receipt response

- **WHEN** the Worker reconnects with evidence for the earlier handoff and its original Receipt command ID
- **THEN** it may retry the receipt RPC with that same command ID and Delivery identity
- **AND** the agent receives no new input during reconciliation

#### Scenario: Retry an offer after an uncertain handoff

- **WHEN** a reconnect or retry returns `HAND_OFF` for a Delivery that may already have submitted input
- **THEN** the Worker performs read-only evidence lookup without attempting native input or Herdr handoff
- **AND** missing evidence leaves the outcome unconfirmed

#### Scenario: Reoffer a Delivery that never submitted input

- **WHEN** a repeated `HAND_OFF` arrives with positive evidence of non-submission and an eligible verified destination
- **THEN** the Worker may submit input under the route selection rules

#### Scenario: Reconnect without evidence

- **WHEN** the Worker cannot establish what happened to the original handoff
- **THEN** reconciliation leaves the outcome unconfirmed and submits no input

### Requirement: Persist the hook correlation binding before input

The Worker SHALL mint an opaque correlation token for each authorized
submission. Before supplying any input, it SHALL obtain acknowledgment
that the server persisted the token digest with the Delivery ID and
intended session in the Delivery record. The record SHALL survive
reconnect and restart. The plaintext token SHALL stay out of the ledger
and diagnostics.

#### Scenario: Lose the response before input

- **WHEN** the Worker cannot confirm that the server persisted the binding
- **THEN** the Worker submits no input until persistence is confirmed

### Requirement: Correlate agent hook Receipts

Azami SHALL provide `azami install hooks` for the Claude Code and Codex
input-acceptance hooks. Each hook SHALL report only the Delivery ID,
correlation token, and observed session ID through the Azami CLI to the
local Worker's Unix socket. The Worker SHALL accept reports only from
peers whose operating system UID it verifies as its own. Hooks SHALL
operate without Member credentials. Only the Worker SHALL submit
`RecordDeliveryReceipt` with hook provenance, using its Worker
credential.

#### Scenario: Forward acceptance through the Worker

- **WHEN** a hook report reaches the Worker over the local socket from a verified peer with the Worker's UID
- **THEN** the Worker sends the Delivery ID, observed session ID, and computed digest to the server with `agent_hook` provenance

#### Scenario: Reject a report from an unverified local peer

- **WHEN** the Worker cannot verify the peer UID or the peer UID differs from its own
- **THEN** the Worker discards the report without submitting a Receipt

### Requirement: Validate hook evidence through the Worker protocol

The Worker protocol SHALL provide an idempotent binding request and
additive optional hook evidence on `RecordDeliveryReceiptRequest`.
The server SHALL require that evidence for `turn_started` and match
the Delivery ID, session ID, and digest against the persisted binding.
Existing Worker evidence for `received` remains valid.

#### Scenario: Recover an agent hook Receipt after reconnect

- **WHEN** an authorized hook reports acceptance with the original Delivery ID, token, and bound session ID
- **THEN** the system records `turn_started` for that Delivery
- **AND** a retry of the same Receipt command does not create a duplicate

#### Scenario: Reject evidence from another session

- **WHEN** a hook reports an otherwise valid token from a different session
- **THEN** the system keeps the Delivery's Receipt unchanged

#### Scenario: Reject a hook Receipt without binding evidence

- **WHEN** a Worker reports `turn_started` without the observed session ID or token digest
- **THEN** the server keeps the Delivery's Receipt unchanged

#### Scenario: Reject a different token from the same session

- **WHEN** an authorized hook reports the correct Delivery and session IDs with a token whose digest differs from the persisted digest
- **THEN** the system keeps the Delivery's Receipt unchanged

### Requirement: Preserve the outbound text envelope

The Worker SHALL compose the delivered text in this order: rendered
shared guidance if applicable, the verbatim submitted body, and a
separately framed correlation token bound to the Delivery and session.
The token SHALL remain outside the ledger Message body.

#### Scenario: Carry body text that resembles a token

- **WHEN** the submitted body contains text that resembles a correlation token
- **THEN** the Worker preserves the body and the hook reads correlation metadata only from the trailing envelope frame

### Requirement: Report quota exhaustion from session-bound rejections

After v0.0.2, Azami SHALL emit a quota-exhaustion notice only for an explicit runtime
rejection tied to the current target session. Silence, timeouts, and
account-level usage SHALL NOT establish that rejection. Account usage
MAY accompany the notice as advisory context. The notice SHALL exclude
credentials and raw provider responses and SHALL NOT change Delivery
Receipt stages or trigger an account switch.

#### Scenario: Observe an explicit quota rejection in the current session

- **WHEN** quota notices are available after v0.0.2 and the adapter observes a quota rejection from the runtime and verifies that it belongs to the current session
- **THEN** the system records an authorized quota notice with its reason and evidence source in ledger-backed status or inbox
- **AND** the notice does not authorize retrying the original input

### Requirement: Record the Member quota block and available resume time

After v0.0.2, for a verified quota rejection, the server SHALL record the affected
Member as blocked for the provider usage limit. When provided, the
notice SHALL retain the resume-time display text and an absolute
timestamp if the time can be resolved. Persist only the resume-time
field and exclude credentials and raw provider responses.

#### Scenario: Record a provider-supplied resume time

- **WHEN** quota notices are available after v0.0.2 and an explicit quota rejection for the bound session supplies a resume time with a resolvable absolute timestamp
- **THEN** status or inbox shows the Member's quota block and the notice retains both the display text and absolute timestamp

#### Scenario: Observe high account usage or a silent session

- **WHEN** a session is silent or account usage is high and the adapter has no matching runtime rejection
- **THEN** the system emits no exhaustion notice for that session

#### Scenario: Observe a rejection from an earlier binding

- **WHEN** a pane hosts a new session and the available rejection identifies the previous session
- **THEN** the system emits no exhaustion notice for the new session

### Requirement: Keep the central Message intent consistent across clients

CLI send requests SHALL use the central API's authorized Run
recipient and command identity. They SHALL expose Message identity and
the Delivery outcome recorded for that command. The Message body,
stage identifiers, and structured error facts SHALL remain independent
of the caller's presentation language.

Formation sends through MCP follow after v0.0.2 and use the same intent.

#### Scenario: Initiate a send through MCP

- **WHEN** Formation sends through MCP are available after v0.0.2 and an authorized caller invokes `azami_send` for a Run recipient
- **THEN** the central API accepts or rejects the same typed send intent as the CLI
- **AND** a successful response may report dispatch acceptance before a Worker or agent Receipt exists

### Requirement: Keep repository communication separate from presentation

The Message delivery path SHALL preserve the text submitted by agents.
Both `[language].communication` and `[language].artifact` SHALL be
language tags in the
[repository policy](../../../../../docs/configuration.md#repository-policy).
Presentation language SHALL resolve independently through personal settings.

#### Scenario: View one Formation in different presentation languages

- **WHEN** two users choose different presentation languages for the same repository
- **THEN** each surface renders its own interface language
- **AND** both users see the same submitted Message, Assignment, and report bodies

### Requirement: Record Member guidance with the Delivery

The Delivery record SHALL store the message key and named arguments
for Azami-authored seating notices and shared Assignment instructions.
Any new Delivery event type SHALL start at `schema_version: 1`.
Consume the Run-start communication tag from `extend-run-lifecycle`
and use the catalog and rendering owned by `add-localized-messages`.

#### Scenario: Read guidance from a recorded Delivery

- **WHEN** a Delivery with Azami-authored guidance is read again after a Worker reconnect
- **THEN** it supplies the original key and named arguments to the renderer without changing the submitted body

#### Scenario: Generate guidance for a repository with its own language policy

- **WHEN** Azami prepares a seating notice or shared Assignment instructions for a repository with `communication = "ja"` and `artifact = "en"` in its `[language]` table
- **THEN** the Worker renders the notice or instructions in Japanese using the Run tag
- **AND** English remains the repository policy for code, comments, documentation, and commit messages


#### Scenario: Defer when the Worker cannot render recorded guidance

- **WHEN** the Worker cannot decode the guidance or the renderer rejects its key or arguments
- **THEN** the Worker records a typed deferral without submitting any portion of the envelope
- **AND** it retains the stored guidance and the original submitted body

#### Scenario: Preserve the communication language of an active Run

- **WHEN** the repository communication setting changes after Run start
- **THEN** the Worker continues to render that Run's guidance using its recorded communication tag
