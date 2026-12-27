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

#### Scenario: Check the live Claude Code identity in a reused pane

- **WHEN** the Worker considers Claude Code socket input on Linux or macOS
- **THEN** it verifies the foreground Claude process's registration for that PID and socket against the seated session before admission and rechecks it before writing
- **AND** a mismatch or unavailable registration yields a typed deferral without user input, with a command to inspect the current panes
- **AND** the Worker neither substitutes a different session for the seat nor resends an earlier Delivery whose outcome remains unknown

#### Scenario: Select one macOS Claude Code socket among other processes

- **WHEN** the foreground process group contains one eligible private Claude Code socket and no other candidate socket
- **THEN** the Worker SHALL verify that process and session and MAY use the socket regardless of unrelated processes entering or leaving the group
- **AND** it SHALL decline input if the selected process generation changes or the connected peer does not match

#### Scenario: Distinguish missing and ambiguous macOS Claude Code sockets

- **WHEN** no eligible private socket exists, or more than one such socket exists in the foreground group
- **THEN** the Worker SHALL defer input and distinguish absence from ambiguity in its diagnostics
- **AND** the native deferral diagnostic SHALL include the Delivery ID, purpose, and notice attempt without including the socket path, process arguments, or message text

#### Scenario: Refuse a macOS Claude Code socket with invalid permissions

- **WHEN** a candidate socket exists with invalid ownership or permissions
- **THEN** the Worker SHALL defer input with the permissions reason even if another candidate socket passes those checks

#### Scenario: Defer an offer when the Worker is at capacity

- **WHEN** a Worker is processing a handoff and its eight pending work offers fill the queue
- **THEN** it records any additional handoff as deferred for Worker capacity without requesting input admission
- **AND** it keeps the current subscription and processes held work in arrival order, one handoff at a time

#### Scenario: Submit one Task to each of eight Members on one Worker

- **WHEN** a coordinator records one Task for each of eight eligible seated Members on the same subscribed Worker with an empty offer backlog
- **THEN** the Server and Worker SHALL have room for the burst without recording a capacity deferral
- **AND** ledger admission, the current binding and the connection generation SHALL still govern each input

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

### Requirement: Expose handoff problems independently of transport

The Worker SHALL report the route, outcome, and typed reason for a
deferred or uncertain Delivery. The server SHALL record these facts in
the ledger and retain a durable notice for the coordinator if no route
can hand off. The CLI exposes the outcome through status or inbox
according to `expose-formation-cli`. A pushed notice MAY supplement
the durable notice.

#### Scenario: Guide a Claude Code approval without assuming a hold

- **WHEN** status or inbox displays a Delivery with an unknown handoff outcome
- **THEN** the CLI provides guidance in English, Japanese, and JSON to check
  the target Claude Code pane and approve the original message once if it is held
- **AND** if the message is gone, the guidance describes possible dialog expiry
  and directs the reader to check Receipts for the same Delivery
- **AND** the guidance does not assert that approval is pending or record a
  provider hold without explicit provider evidence
- **AND** an absent Receipt does not trigger another submission or a route change
- **AND** the guidance explains Operator abandonment after the input lease
  and grace period and how the Assignee can work from the original Assignment

#### Scenario: Report deferral when no native route is verified

- **WHEN** no native route can hand off and any pushed notice is unavailable
- **THEN** the Worker defers without sending input
- **AND** the coordinator can read the recorded route and reason through status or the durable notice in inbox

#### Scenario: Reject an Assignment command ID that cannot be delivered

- **WHEN** the coordinator creates an Assignment with a blank command ID or a
  command ID containing control characters
- **THEN** the CLI and server reject the command as invalid arguments before
  creating the Assignment or its Delivery

#### Scenario: Defer a previously stored Delivery with an invalid frame ID

- **WHEN** a Worker receives a handoff offer for a previously stored Delivery
  whose original ID cannot be represented in a Delivery frame
- **THEN** the Worker records a no-eligible-native-route deferral for that ID and
  logs the invalid Delivery ID reason
- **AND** the Worker neither binds the Delivery nor starts input
- **AND** the Worker continues processing other offers

#### Scenario: Report unavailable observation before input admission

- **WHEN** the offered session's snapshot fails or exceeds the Delivery budget,
  or the initial macOS socket observation is unavailable or exceeds that budget
- **THEN** the Worker reports an observation-unavailable deferral without binding
  the Delivery or requesting input admission
- **AND** the server records the reason and the CLI directs the coordinator to
  check the Worker observation and the target pane

#### Scenario: Defer an oversized Codex queue payload before input admission

- **WHEN** a verified Codex queue route would need a `--message=` argument
  exceeding 128 KiB, including the prefix, rendered Assignment header, body,
  Delivery frame, and terminal NUL
- **THEN** the Worker starts no queue input process, binds no Delivery session,
  and requests no input admission
- **AND** the Worker reports a payload-too-large deferral if the server
  advertises support for that reason, and logs the reason without the payload
- **AND** the server records the reason using an Event version gated by Ledger
  reader compatibility
- **AND** status and inbox tell the coordinator the assignee can read the
  original Assignment in inbox and suggest a shorter body for future handoffs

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

#### Scenario: Include Assignment context in native input

- **WHEN** a Worker hands an Assignment Message to a verified Codex or Claude Code session
- **THEN** it prepends the Run ID, recipient Member ID, Assignment ID, and a result Report command with standard-input guidance in the Worker's presentation language
- **AND** the header includes a read-only inbox command for the same Run and Member so the recipient can read the recorded allowed paths and acceptance criteria
- **AND** it preserves the original coordinator body and trailing Delivery frame
- **AND** the original binding, Receipt correlation, and duplicate input rules continue to apply

#### Scenario: Receive a matching agent hook receipt

- **WHEN** an agent-side hook proves acceptance of the input for the original Delivery and bound session
- **THEN** the Worker reports `turn_started` with agent-hook provenance
- **AND** it leaves `received` unconfirmed unless the Worker independently verified pane handoff

#### Scenario: Launch the installed Codex hook without the Worker's runtime environment

- **WHEN** Codex invokes the installed handler for a framed prompt from an App Server that does not share the Worker's runtime environment
- **THEN** the handler submits to its recorded local Worker endpoint through the usual same-user and Delivery correlation checks
- **AND** if the local submission is unacknowledged, the handler preserves a bounded local diagnostic without exposing the prompt or correlation token and lets the prompt proceed

#### Scenario: Preserve a hook Receipt across a connection failure

- **WHEN** the Worker accepts a complete hook Receipt while disconnected, or loses the connection or acknowledgment before the server confirms the Receipt
- **THEN** the running Worker retains that Receipt and submits it after reconnecting using its original command ID and evidence
- **AND** retries record the Receipt at most once without submitting input again

#### Scenario: Observe an acceptance signal without a hook receipt

- **WHEN** a runtime or transport reports acceptance but no matching agent hook receipt is available
- **THEN** the Worker keeps the signal as supporting evidence without recording `turn_started`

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
- **THEN** the Worker performs read-only evidence lookup without attempting another input route
- **AND** missing evidence leaves the outcome unconfirmed

#### Scenario: Reoffer a Delivery that never submitted input

- **WHEN** a repeated `HAND_OFF` arrives with positive evidence of non-submission and an eligible verified destination
- **THEN** the Worker may submit input under the route selection rules

#### Scenario: Recover an offer after replacing the server

- **WHEN** a Worker subscribes in a new generation and reports a verified destination for a fenced Delivery reserved only in an earlier generation
- **AND** the Assignment is still open at the same binding and the Ledger records no input admission, Receipt, or deferral for the Delivery
- **THEN** the server reserves the same Delivery ID for the new generation in a serialized Ledger write and offers it after commit, without requiring an Assignment retry
- **AND** the earlier generation cannot obtain input admission for the replaced offer
- **AND** an offer without a recorded outcome can delay subsequent offers only for a bounded interval

#### Scenario: Reconnect without evidence

- **WHEN** the Worker cannot establish what happened to the original handoff
- **THEN** reconciliation leaves the outcome unconfirmed and submits no input

### Requirement: Persist the hook correlation binding before input

The Worker SHALL mint an opaque correlation token for each authorized
submission. Before supplying any input, it SHALL obtain acknowledgment
that the server persisted the token digest with the Delivery ID and
opaque destination binding and separately verified native session ID
in the Delivery record. The record SHALL survive reconnect and restart.
The plaintext token SHALL stay out of the ledger and diagnostics.

#### Scenario: Lose the response before input

- **WHEN** the Worker cannot confirm that the server persisted the binding
- **THEN** the Worker submits no input until persistence is confirmed

#### Scenario: Read an older binding

- **WHEN** the ledger contains a historical binding without a native session ID
- **THEN** replay can read the binding
- **AND** the binding authorizes neither new native input nor a hook Receipt

### Requirement: Correlate agent hook Receipts

Azami SHALL provide `azami hooks install` for the Claude Code and Codex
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
the Delivery ID, native session ID, and digest against the persisted
binding. Existing Worker evidence for `received` remains valid.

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

The Worker SHALL compose the native Delivery envelope from the verbatim
submitted body and a trailing, separately framed correlation token
bound to the Delivery and session.
The token SHALL remain outside the ledger Message body.

#### Scenario: Carry body text that resembles a token

- **WHEN** the submitted body contains text that resembles a correlation token
- **THEN** the Worker preserves the body and the hook reads correlation metadata only from the trailing envelope frame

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
[repository policy](../../../../../../docs/configuration.md#repository-policy).
Presentation language SHALL resolve independently through personal settings.

#### Scenario: Preserve the submitted body when a reader changes language

- **WHEN** a reader changes its presentation language before reading a recorded Message
- **THEN** the submitted Message body remains unchanged

### Requirement: Explain native input and hook receipt failures

The Worker SHALL expose the failed stage and a safe reason when native
input is definitively refused or a reply does not confirm admission.
Diagnostics SHALL direct the operator to Delivery evidence and SHALL NOT
suggest repeating input based on a missing reply. Definitive non-submission
continues to use the existing Delivery deferral evidence.

#### Scenario: Lose the input admission reply

- **WHEN** the Worker does not confirm input admission
- **THEN** its diagnostic identifies the failed step and directs the operator to inspect Team status without resending
- **AND** it does not record definitive non-submission from the missing reply

#### Scenario: Attempt admission after a Receipt is recorded

- **WHEN** the Server reports a recorded Delivery outcome while the Worker is checking admission
- **THEN** the Worker reports that the outcome is recorded and directs the operator to inspect Team status without resending
- **AND** the Worker does not describe the Delivery as refused before input or make a new native submission

#### Scenario: Reject an oversized native input before admission

- **WHEN** the rendered input exceeds the Codex queue size limit
- **THEN** the Worker directs the operator to Team status and the destination Worker's status even when it cannot persist the size deferral

#### Scenario: Fail to forward a Claude Code hook Receipt

- **WHEN** a valid framed hook receipt cannot obtain local acknowledgement
- **THEN** the hook leaves one bounded local diagnostic with the failure and Worker status guidance when the provider directory is writable
- **AND** it omits the prompt, session ID and correlation token and lets the agent continue
