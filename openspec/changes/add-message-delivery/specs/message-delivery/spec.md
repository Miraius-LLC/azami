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
It SHALL support Claude Code native session input, the Codex native
queue, and Herdr handoff to an existing agent. The Worker SHALL prefer
the applicable verified native route. It MAY use Herdr for the same
verified target under server policy when the native route cannot be
used and no native input was submitted.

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

The Herdr adapter SHALL send input only when the host guarantees the
intended session at submission. It SHALL use an expected-session
precondition when available. With an equivalent host guarantee, it
SHALL also match the session immediately before and after submission.
If the guarantee is unavailable, the Worker SHALL defer the Delivery,
expose the reason, and notify the coordinator.

#### Scenario: Reject replacement at submission

- **WHEN** the session changes after the initial check but before the host evaluates the submission precondition
- **THEN** the host rejects submission without sending text or submit keys to the replacement

#### Scenario: Defer when the host offers only before and after observations

- **WHEN** the host cannot guarantee the binding through submission
- **THEN** the Worker leaves the Delivery pending with a visible reason and notifies the coordinator without sending any input

#### Scenario: Retain uncertainty when post-submission verification fails

- **WHEN** the guarded route uses before and after checks and the session differs or cannot be observed after possible submission
- **THEN** the Worker retains uncertainty without recording `received` or automatically sending again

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

### Requirement: Report quota exhaustion from session-bound rejections

Azami SHALL emit a quota-exhaustion notice only for an explicit runtime
rejection tied to the current target session. Silence, timeouts, and
account-level usage SHALL NOT establish that rejection. Account usage
MAY accompany the notice as advisory context. The notice SHALL exclude
credentials and raw provider responses and SHALL NOT change Delivery
Receipt stages or trigger an account switch.

#### Scenario: Observe an explicit quota rejection in the current session

- **WHEN** the adapter observes a quota rejection from the runtime and verifies that it belongs to the current session
- **THEN** the system can send an authorized quota notice carrying the reason and evidence source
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

#### Scenario: Initiate a send through MCP

- **WHEN** an authorized caller invokes `azami_send` for a Run recipient
- **THEN** the central API accepts or rejects the same typed send intent as the CLI
- **AND** a successful response may report dispatch acceptance before a Worker or agent Receipt exists

### Requirement: Keep repository communication separate from presentation

The Message delivery path SHALL preserve the text submitted by agents.
Azami-authored seating notices and shared Assignment instructions SHALL
use the repository's `[language].communication` resolved through
shared configuration. The repository's `[language].artifact` SHALL
describe deliverable language. Both values are language tags in
`azami.toml`. Presentation language SHALL resolve through personal
settings independently of repository policy.

#### Scenario: View one Formation in different display languages

- **WHEN** two users choose different presentation languages for the same repository
- **THEN** each surface renders its own interface language
- **AND** both users see the same submitted Message, Assignment, and report bodies

#### Scenario: Generate guidance for a repository with its own language policy

- **WHEN** Azami prepares a seating notice or shared Assignment instructions for a repository with `communication = "ja"` and `artifact = "en"` in its `[language]` table
- **THEN** it selects the notice or instructions in Japanese
- **AND** English remains the repository policy for code, comments, documentation, and commit messages
