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

Adapters SHALL observe the live runtime version and verify native
route availability separately from the runtime definition.
`azami-agent-runtime` SHALL remain independent of Formation, Herdr,
localization, application configuration, and server access.

#### Scenario: Report a runtime with incomplete information

- **WHEN** the adapter recognizes Codex and cannot establish its version or native queue availability for this session
- **THEN** it retains the canonical runtime identity and represents the unverified facts as unknown
- **AND** the Worker uses only independently verified routes to that session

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

- **WHEN** native input was unavailable or was rejected before any input and the same live agent is verified in Herdr
- **THEN** the Worker may use the Herdr route under server policy
- **AND** the handoff stays associated with the same Delivery

#### Scenario: Defer after an ambiguous submission

- **WHEN** a native attempt times out after input could have been submitted
- **THEN** the Worker records the uncertainty and leaves the missing Receipt unconfirmed
- **AND** it does not submit through Herdr or repeat the native input automatically

#### Scenario: Reject a replaced session

- **WHEN** the offered pane is now occupied by a different session
- **THEN** the Worker defers the Delivery without submitting its text to that pane

### Requirement: Record Receipt stages from matching evidence

The server SHALL record `sent` when it accepts the Message for
dispatch. The Worker SHALL report `received` only for verified
handoff and `turn_started` only from agent-side evidence bound to
that input and session. It SHALL preserve Receipt provenance and
leave stages without adequate evidence unconfirmed.

#### Scenario: Observe Claude Code socket progress

- **WHEN** a Claude Code socket write completes without a matching agent-side submission receipt
- **THEN** the Worker retains the transport observation and leaves turn start unconfirmed

#### Scenario: Observe Codex queue insertion

- **WHEN** the Codex queue reports successful insertion without a matching acceptance signal
- **THEN** the Worker retains queue insertion evidence without recording pane handoff or turn start on that fact alone

#### Scenario: Receive a matching input acceptance signal

- **WHEN** agent-side evidence proves acceptance of the submitted input for the original Delivery and bound session
- **THEN** the Worker reports `turn_started` with its provenance
- **AND** it reports any weaker stage only when that stage is supported by the same or other matching evidence

#### Scenario: Observe Herdr handoff

- **WHEN** Herdr confirms input submission to the verified pane
- **THEN** the Worker reports `received` with Worker provenance
- **AND** a visible change or transition to working leaves `turn_started` unconfirmed without matching agent evidence

### Requirement: Reconcile without repeating agent input

For a `RECONCILE` offer, the Worker SHALL look up matching evidence
for the original Delivery without submitting input. It SHALL preserve
the command identity when retrying an already observed Receipt.

#### Scenario: Reconnect after a lost Receipt response

- **WHEN** the Worker reconnects with evidence for the earlier handoff and its original Receipt command ID
- **THEN** it may retry the receipt RPC with that same command ID and Delivery identity
- **AND** the agent receives no new input during reconciliation

#### Scenario: Reconnect without evidence

- **WHEN** the Worker cannot establish what happened to the original handoff
- **THEN** reconciliation leaves the outcome unconfirmed and submits no input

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
