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

### Requirement: Load strict versioned runtime definitions

`azami-agent-runtime` SHALL embed v1 TOML for Claude Code and Codex.
Each `AgentDefinition` SHALL require an integer format `version`,
stable `id`, and canonical `display_name`, with an optional typed
`native_delivery` candidate. The loader SHALL check the definition
format version before validating version-specific fields. Version 1
SHALL reject unknown keys and unsupported native routes.

#### Scenario: Load the bundled v1 definitions

- **WHEN** the runtime library reads its bundled definitions
- **THEN** the stable IDs `claude-code` and `codex` resolve to their canonical product names and the typed candidates `session-socket` and `session-queue`, respectively
- **AND** the definitions expose no live session version or availability

#### Scenario: Reject an unknown field in the current format

- **WHEN** a version 1 definition contains an unknown key
- **THEN** the parser rejects the definition and identifies the invalid field

#### Scenario: Check the version before the current format fields

- **WHEN** a valid TOML document declares an unsupported integer format version and includes a key unknown in version 1
- **THEN** the parser reports the unsupported version before checking the version 1 fields

### Requirement: Observe live runtime facts at the adapter

Adapters SHALL verify native route availability for the bound session
at handoff. They SHALL retain an observed CLI version only as a
diagnostic fact. `azami-agent-runtime` SHALL remain independent of
Formation, Herdr, localization, application configuration, and server
access.

#### Scenario: Report a runtime with incomplete information

- **WHEN** the adapter recognizes Codex and cannot establish its version or native queue availability for this session
- **THEN** it retains the canonical runtime identity and represents the unverified facts as unknown
- **AND** the Worker uses only independently verified routes to that session

#### Scenario: Select native delivery with an unknown CLI version

- **WHEN** the adapter verifies the live session's native capability and cannot observe its installed CLI version
- **THEN** version uncertainty alone does not prevent use of that verified route

### Requirement: Select a verified handoff route

For a `HAND_OFF` offer, the Worker SHALL bind the destination to the
intended live agent session and verify route availability before input.
It SHALL support Claude Code native session input and the Codex native
queue. The Worker SHALL prefer the applicable verified native route.
It MAY use Herdr under server policy if the native route cannot be
used, no native input was submitted, and the host can enforce the
expected-session precondition for the same verified target.

#### Scenario: Use an applicable native route

- **WHEN** the target is an existing Claude Code or Codex session with verified native availability
- **THEN** the Worker uses that runtime's native route for the offered Delivery

#### Scenario: Use Herdr after a known native non-submission

- **WHEN** native input was unavailable or was rejected before any input and the Herdr host can guarantee submission to the same live session
- **THEN** the Worker may use the Herdr route under server policy
- **AND** the handoff stays associated with the same Delivery

#### Scenario: Defer after an ambiguous submission

- **WHEN** a native attempt times out after input could have been submitted
- **THEN** the Worker records the uncertainty and leaves the missing Receipt unconfirmed
- **AND** it does not submit through Herdr or repeat the native input automatically

#### Scenario: Reject a replaced session

- **WHEN** the offered pane is now occupied by a different session
- **THEN** the Worker defers the Delivery without submitting its text to that pane

### Requirement: Bind Herdr submission to the intended session

The Herdr adapter SHALL send input only through a host-enforced
expected-session precondition covering text and submission. When the
host lacks that precondition, the Worker SHALL defer delivery without
sending input.

#### Scenario: Reject replacement at submission

- **WHEN** the session changes before the host evaluates the submission precondition
- **THEN** the host rejects submission without sending text or submit keys to the replacement

#### Scenario: Defer when the host lacks the precondition

- **WHEN** the host offers no expected-session precondition
- **THEN** the Worker leaves the Delivery pending without sending input

### Requirement: Expose handoff problems independently of transport

The Worker SHALL record a deferred or uncertain Delivery outcome and
its reason in the existing ledger. The coordinator SHALL be able to
see that outcome through status or inbox. A pushed notice MAY
supplement the ledger record.

#### Scenario: Report deferral when no notification transport is available

- **WHEN** the Herdr host cannot guard submission and a notice cannot be delivered
- **THEN** the coordinator can still read the pending outcome and reason through status or inbox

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

- **WHEN** Herdr confirms input submission to the verified pane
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

### Requirement: Correlate agent hook Receipts

Azami SHALL provide `azami install hooks` for the Claude Code and Codex
input-acceptance hooks. Each hook SHALL report the Delivery ID,
correlation token, and observed session ID through the Azami CLI.
A `turn_started` Receipt SHALL require an authorized match to the
original Delivery and session binding.

#### Scenario: Recover an agent hook Receipt after reconnect

- **WHEN** an authorized hook reports acceptance with the original Delivery ID, token, and bound session ID
- **THEN** the system records `turn_started` for that Delivery
- **AND** a retry of the same Receipt command does not create a duplicate

#### Scenario: Reject evidence from another session

- **WHEN** a hook reports an otherwise valid token from a different session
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

Azami SHALL emit a quota-exhaustion notice only for an explicit runtime
rejection tied to the current target session. Silence, timeouts, and
account-level usage SHALL NOT establish that rejection. Account usage
MAY accompany the notice as advisory context. The notice SHALL exclude
credentials and raw provider responses and SHALL NOT change Delivery
Receipt stages or trigger an account switch.

#### Scenario: Observe an explicit quota rejection in the current session

- **WHEN** the adapter observes a quota rejection from the runtime and verifies that it belongs to the current session
- **THEN** the system records an authorized quota notice with its reason and evidence source in ledger-backed status or inbox
- **AND** the notice does not authorize retrying the original input

#### Scenario: Observe high account usage or a silent session

- **WHEN** a session is silent or account usage is high and the adapter has no matching runtime rejection
- **THEN** the system emits no exhaustion notice for that session

#### Scenario: Observe a rejection from an earlier binding

- **WHEN** a pane hosts a new session and the available rejection identifies the previous session
- **THEN** the system emits no exhaustion notice for the new session

### Requirement: Keep the central Message intent consistent across clients

CLI and MCP send requests SHALL use the central API's authorized Run
recipient and command identity. They SHALL expose Message identity and
the Delivery outcome recorded for that command. The Message body,
stage identifiers, and structured error facts SHALL remain independent
of the caller's presentation locale.

#### Scenario: Issue credentials for an agent Member

- **WHEN** an agent Member obtains a credential for authorized server operations
- **THEN** the local Worker issues a short-lived Member token only after verifying the live pane and session binding

#### Scenario: Initiate a send through MCP

- **WHEN** an authorized caller invokes `azami_send` for a Run recipient
- **THEN** the central API accepts or rejects the same typed send intent as the CLI
- **AND** a successful response may report dispatch acceptance before a Worker or agent Receipt exists

### Requirement: Keep repository communication separate from presentation

The Message delivery path SHALL preserve the text submitted by agents.
Both `[language].communication` and `[language].artifact` SHALL be
language tags in `azami.toml`. Presentation language SHALL resolve
independently through personal settings.

#### Scenario: View one Formation in different display languages

- **WHEN** two users choose different presentation languages for the same repository
- **THEN** each surface renders its own interface language
- **AND** both users see the same submitted Message, Assignment, and report bodies

### Requirement: Render Member guidance in the Worker

The ledger SHALL record the resolved communication tag at Run start.
For seating notices and shared Assignment instructions, the server
SHALL store a message key and named arguments. The Worker SHALL render
that guidance through `azami-i18n` using the recorded Run tag.

#### Scenario: Generate guidance for a repository with its own language policy

- **WHEN** Azami prepares a seating notice or shared Assignment instructions for a repository with `communication = "ja"` and `artifact = "en"` in its `[language]` table
- **THEN** the Worker renders the notice or instructions in Japanese using the Run tag
- **AND** English remains the repository policy for code, comments, documentation, and commit messages


#### Scenario: Preserve the communication language of an active Run

- **WHEN** the repository communication setting changes after Run start
- **THEN** the Worker continues to render that Run's guidance using its recorded communication tag
