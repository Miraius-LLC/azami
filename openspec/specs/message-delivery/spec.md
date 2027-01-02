# message-delivery Specification

## Purpose

Record why a native Delivery did not send input, and preserve input evidence
when an attempt may already have reached its destination.

Requirements that call for input admission apply to the native route that
uses an admission permit. The [direct window route](../direct-delivery/spec.md)
uses its own offer, window check, and outcome rules. Both routes use the
applicable local hook settings requirements below.

## Requirements

### Requirement: Record native route selection failures before input

The Worker SHALL record a deferral when a native route probe reaches its
deadline before input admission. It SHALL use the existing deadline
non-submission reason when the Ledger accepts that Event and the existing
observation-unavailable reason when that Event is gated. Recovery checks
SHALL distinguish temporary foreground changes and inconsistent pane
observations from a verified change of destination.

#### Scenario: Route probe expires before input

- **WHEN** a native route probe expires before the Worker requests input admission
- **THEN** the Delivery records the deferral and its deadline reason through existing Delivery reporting
- **AND** the Worker sends no agent input
- **AND** if an older Ledger reader gates the deadline detail, the Delivery records an observation-unavailable deferral

#### Scenario: A macOS foreground reobservation expires

- **WHEN** a transient foreground mismatch prompts another socket observation and that observation times out
- **THEN** the Delivery records the deadline as the deferral cause and the Worker diagnostic retains the earlier foreground evidence

#### Scenario: Foreground changes while checking recovery

- **WHEN** a read-only recovery check cannot verify the route because the foreground process changed during observation
- **THEN** the Delivery remains eligible for a later check of the original destination
- **AND** a verified change of the target pane, binding, or native session still blocks recovery
- **AND** the check obtains no input admission and submits no input

### Requirement: Distinguish pre-write deadlines after admission

After admission, the Worker SHALL report definitive non-submission with
the deadline reason if pre-write session observation or Claude socket
preparation exhausts the deadline. The report SHALL identify the
original input admission.

#### Scenario: The deadline expires before the macOS socket can receive input

- **WHEN** socket connection, write readiness, or the final socket observation expires before any input can be sent
- **THEN** the Worker reports the existing deadline non-submission reason for the original admission

#### Scenario: Session reobservation or Linux socket preparation expires

- **WHEN** session reobservation, Linux socket connection, or final Linux socket observation expires before any input can be sent
- **THEN** the Worker reports the existing deadline non-submission reason for the original admission

#### Scenario: An operation fails before the deadline

- **WHEN** connection fails or observation is unavailable before the deadline
- **THEN** the Worker reports unavailability for the original admission

#### Scenario: The deadline expires after partial socket input

- **WHEN** the deadline expires after the Worker may have sent some input
- **THEN** the Worker leaves the outcome uncertain and reconciles the original attempt without sending again

### Requirement: Remove local delivery receipt hooks

Azami SHALL provide `azami hooks uninstall` to remove its managed Claude
Code, Codex, and Antigravity CLI delivery receipt hooks and companion
settings. It SHALL validate both Claude Code and Codex settings before
writing either file, and inspect Antigravity CLI only after those removals
complete. It SHALL preserve unrelated settings, prune emptied hook
containers, succeed without writing when absent, and update each changed
file atomically.

#### Scenario: Round trip on an existing provider configuration

- **WHEN** an operator installs and removes the Azami delivery receipt hooks without intervening changes
- **THEN** each touched provider settings file contains the original settings, with any hook containers emptied by removal pruned

#### Scenario: Preserve unrelated hooks and later edits

- **WHEN** a provider configuration also contains user settings or other hooks
- **THEN** removal preserves those settings and hooks

#### Scenario: Remove a hook that is absent

- **WHEN** none of the supported providers has an installed Azami delivery receipt hook
- **THEN** removal succeeds without creating or rewriting settings files

#### Scenario: Reject malformed Claude Code or Codex settings before writing

- **WHEN** either Claude Code's or Codex's JSON is invalid or a candidate hook's ownership is ambiguous
- **THEN** Azami reports the failure before changing either the Claude Code or Codex settings file, and does not touch Antigravity CLI settings

#### Scenario: Remove Antigravity CLI hooks after Claude Code and Codex

- **WHEN** `azami hooks uninstall` runs across all providers
- **THEN** Azami validates and completes any Claude Code and Codex removals first and then inspects and removes managed Antigravity CLI hooks and companion settings

### Requirement: Serialize local delivery receipt hook writes

Azami SHALL use the same per-settings-file lock for `azami hooks install` and
`azami hooks uninstall`. It SHALL hold the lock from final snapshot comparison
through atomic replacement. If Azami cannot acquire the lock because another
writer holds it, or finds that the settings changed since it read them, it SHALL
preserve that file and report `hook_settings_conflict`. If a preceding provider
file was already updated, the diagnostic SHALL report that partial result.

#### Scenario: Preserve settings when another hook command is updating them

- **WHEN** another Azami hook command holds the lock for settings that would be changed
- **THEN** the competing command returns `hook_settings_conflict` without replacing those settings
- **AND** the diagnostic gives the original command as the next action after the competing command finishes

#### Scenario: Preserve a newer settings snapshot

- **WHEN** the final comparison finds settings different from the snapshot used to compute the update
- **THEN** Azami returns `hook_settings_conflict` and preserves the newer settings

### Requirement: Locate a native Delivery deadline before input

The Worker SHALL emit one structured diagnostic for a known native
Delivery deadline before input. It SHALL include the Delivery ID,
attempt start, Bind and Begin start offsets and durations when attempted,
permit time remaining at acknowledgement when available, and the last
stage. It SHALL omit input text, credentials, and pane contents.

#### Scenario: Admission or adapter work exhausts the budget

- **WHEN** native Delivery expires before input during admission, session reobservation, or endpoint preparation
- **THEN** the diagnostic identifies the last stage and includes the available admission timings
- **AND** the Worker keeps the existing Delivery disposition and recovery behavior

#### Scenario: A foreground retry reaches its own limit

- **WHEN** macOS Claude foreground reobservation uses its retry budget while the overall Delivery budget still has time
- **THEN** the Worker retains the selection diagnostic and its reobservation details

#### Scenario: The admission wait ends without a reply

- **WHEN** Bind or Begin reaches a known deadline without a conclusive reply
- **THEN** the deadline diagnostic preserves the unconfirmed admission outcome and advises checking the Delivery before resending
- **AND** an admission retry interrupted by Worker shutdown does not produce a deadline diagnostic

#### Scenario: The deadline expires after Begin acknowledges

- **WHEN** the Worker receives Begin's acknowledgement and the deadline expires before adapter invocation
- **THEN** the deadline diagnostic identifies the stage after acknowledgement

#### Scenario: Delivery sends input or has an uncertain handoff

- **WHEN** the Worker sends input successfully or may already have submitted it
- **THEN** it emits no pre-input deadline diagnostic for the attempt

### Requirement: Codex delivery checks its thread store

The Worker SHALL verify the exact pane thread before admission when it can
pin the queue RPC to the same Codex endpoint. An inconclusive lookup
SHALL preserve the existing binding and admission checks.

#### Scenario: The selected executable cannot see the pane thread

- **WHEN** the pinned Codex endpoint reports that the pane thread is absent
- **THEN** the Worker defers delivery without requesting input admission or issuing the queue RPC
- **AND** the delivery and Member observation show the store diagnostic

#### Scenario: The queue RPC fails after admission

- **WHEN** the Worker's Codex queue RPC fails or its reply is unavailable
- **THEN** the Worker records a fixed diagnostic category
- **AND** it preserves the uncertain outcome without recording the input body or the raw response

#### Scenario: An unadmitted Message notice reaches a missing Codex thread

- **WHEN** the pinned endpoint reports that the pane thread is absent before the notice is bound or admitted
- **THEN** the Worker SHALL use the existing bounded notice retry
- **AND** sender lookups SHALL show the cause during retries and after expiry
- **AND** the first successful admission SHALL permit only one input

### Requirement: Own the lifetime of a dedicated Codex launch

On Unix hosts that support the terminal integration, `azami agent create
codex` SHALL launch a dedicated local App Server and its foreground TUI.
The command SHALL use a private listener unique to the launch, whose
verification and sole-conversation input checks follow
[`direct-delivery`](../direct-delivery/spec.md). It SHALL clean up its
processes and listener when the TUI exits or either Azami launch process is
stopped. An ordinary terminal SHALL be sufficient to start the command.

#### Scenario: A launch is interrupted before the TUI is ready

- **WHEN** the launcher or guardian exits while the listener is starting
- **THEN** the surviving owner stops the launched processes and removes the private listener

#### Scenario: The guardian exits while the TUI is open

- **WHEN** the guardian is stopped after the TUI starts
- **THEN** the launcher stops the process group and restores its terminal

### Requirement: Show when an unoffered Message is waiting for a connection

The Server SHALL distinguish a disconnected recipient in sender-facing delivery status.

#### Scenario: The recipient is disconnected before the first offer

- **WHEN** a Member sends a Message or lists sent Messages, and the recipient's Worker is disconnected before the first offer
- **THEN** the response SHALL show that delivery waits for the recipient's machine to connect
- **AND** waiting for the recipient's first conversation takes precedence over connection status

### Requirement: Wait for confirmation while reconciling a Message

While the Worker is checking the same offer without writing additional input,
the sent list and lookup SHALL show confirmation pending and the Server SHALL
withhold the unknown-outcome notification. The existing duplicate-input
prevention SHALL continue to apply.

#### Scenario: A Receipt arrives during reconciliation

- **WHEN** a Worker reports ongoing read-only reconciliation and the original Message later gets a start Receipt
- **THEN** the Message shows started and no unknown-outcome notification is created

#### Scenario: Reconciliation ends without confirmation

- **WHEN** a direct offer remains unconfirmed when the check ends or the disconnected Worker's lease lapses, including when no outcome report was received
- **THEN** the sender can see the unknown outcome and receives at most one notification

#### Scenario: A Message body expires

- **WHEN** a Message body expires without delivery evidence
- **THEN** the sender receives at most one notification for that delivery

#### Scenario: A Worker reconnects within its lease

- **WHEN** a Worker reconnects before its previous lease lapses and receives a read-only reoffer
- **THEN** the sent list and lookup show confirmation pending without notifying the sender

#### Scenario: The Codex endpoint stays unavailable on a connected Worker

- **WHEN** the Codex endpoint stays unavailable throughout the delivery time budget for a read-only check
- **THEN** the Worker makes one last bounded read-only check on its existing heartbeat schedule before reporting an unconfirmed outcome once
- **AND** the Server preserves any recorded Codex queue acceptance
- **AND** confirmation from a returning endpoint or a Receipt follows the existing outcome path

### Requirement: Short lookup after a recorded Message write

A recorded Message's terminal response SHALL use its eight-digit lookup reference when available and preserve the sender's Team scope. Uncertain write guidance and JSON SHALL continue to use the original full identifiers.

#### Scenario: A Message is recorded on the sending seat

- **WHEN** the terminal reports a recorded Message with an eight-digit reference
- **THEN** its lookup command uses that reference and supplies no destination or body

### Requirement: Record verified Claude socket handoff separately from turn start

The Worker SHALL record a Worker-sourced `received` Receipt when it writes
the complete Delivery frame to the verified Claude Code socket. Turn start
SHALL still require separate agent-side evidence.

#### Scenario: A complete write reaches a verified socket

- **WHEN** a Worker writes the complete frame to the verified destination socket
- **THEN** it records `received` once for the admitted Delivery even without a turn-start Receipt

#### Scenario: The Server connection drops before the Receipt is confirmed

- **WHEN** a Worker has written the complete frame and loses its Server connection before recording the Receipt is confirmed
- **THEN** it retains the Receipt for that Delivery in memory and retries it with the same Command ID on reconnection as the same Node
- **AND** this retry does not write any input to the socket

#### Scenario: A write can have sent only part of a frame

- **WHEN** a socket write can have sent bytes but the Worker cannot confirm the complete frame was written
- **THEN** it leaves input unconfirmed and does not resend automatically

#### Scenario: Codex acknowledges queue insertion

- **WHEN** Codex acknowledges queue insertion without evidence of input acceptance
- **THEN** the Worker does not use the acknowledgement as a Receipt

### Requirement: Record permission before native input and reconcile its original attempt

A native offer SHALL be fenced to the current destination and Worker
generation. A provider write SHALL require committed input permission for
the offer. A Receipt SHALL identify its original attempt. A possible
submission SHALL remain unresolved until reconciled and SHALL NOT
authorize another submission.

#### Scenario: An offer is stale or permission is missing

- **WHEN** a native offer has no current committed input permission
- **THEN** there SHALL be no provider write
- **AND** missing capability, expired permission, unverified destination, or oversized input SHALL retain its refusal or deferral reason

#### Scenario: Native input may already have started

- **WHEN** the provider response is uncertain after possible input
- **THEN** recovery SHALL keep the original attempt and SHALL NOT repeat the input
- **AND** a correlated late Receipt can settle that attempt

#### Scenario: Submission is verified not to have happened

- **WHEN** recovery verifies that the original attempt did not send input
- **THEN** the original Delivery MAY be offered again through the current recovery path

### Requirement: Keep hook ownership and reject unsupported evidence

Hook install and uninstall SHALL preserve unverified definitions. Current
native hook evidence SHALL pass the supported marker, conversation, and
input admission checks. An invalid or unsupported Azami marker SHALL NOT
authorize Delivery or be treated as an ordinary prompt. A durable Receipt
SHALL remain eligible for forwarding through the verified local listener
after an interruption.

#### Scenario: Hook repair finds a routing conflict

- **WHEN** an existing hook definition cannot be verified as owned
- **THEN** the installer SHALL leave it intact and indicate the conflict

### Requirement: Use the current window for missing-window notices

The Server SHALL determine window availability from observations taken after reading the waiting Delivery rows. A missing window SHALL still produce its sender notice on the same dispatch.

#### Scenario: A waiting conversation attaches during dispatch

- **WHEN** the recipient's conversation attaches after the Server takes the window inventory used to prepare the query and before it reads the waiting rows
- **THEN** the Server offers the original Message to the attached conversation
- **AND** it does not record a missing-window notice for that Message

#### Scenario: The seated window changes while input is in progress

- **WHEN** a Message or Report has been offered to the recorded window without a confirmed outcome, and the same conversation's seat is corrected to another window
- **THEN** the Server notifies the sender once and does not submit the same input to the new window
- **AND** this applies whether the seat followed its conversation or a Member move corrected it

#### Scenario: The seated window remains absent

- **WHEN** the window is still absent when the Server reads the current observations for a waiting Message
- **THEN** the Server offers the sender notice in the same dispatch

### Requirement: Surface readable Messages awaiting conversation input

A successful human-readable Member command using a verified Formation
preparation, including a coordinator command, SHALL append at most one localized waiting-Message hint to
standard error. It SHALL use an existing response and point to the
verified Member's inbox history.

#### Scenario: Read two waiting Messages during a turn

- **WHEN** a verified Member runs a human-readable command while two
  Messages wait for input into that Member's active conversation
- **THEN** its final standard error line reports two waiting Messages
  and points to `azami message read --history`
- **AND** the suggested command can read both bodies before the turn ends

#### Scenario: Decide which items count

- **WHEN** delivery is still waiting for input, including queue acceptance
  without pickup or an unconfirmed input outcome
- **THEN** a readable Message for this Member counts once
- **AND** confirmed input, expired bodies and Tasks do not count

#### Scenario: No human hint is due

- **WHEN** a Member runs a command with no readable waiting Messages, or
  runs it in JSON mode
- **THEN** the hint is absent and the normal command output is unchanged

#### Scenario: Match a read Message to its later input

- **WHEN** the Member reads a waiting Message through the suggested
  history command and it later enters the conversation
- **THEN** the two presentations identify the same Message with the
  same short reference during ordinary delivery
- **AND** the history read does not acknowledge or withdraw the delivery

### Requirement: Retain and document stock Claude Delivery in v0.0.3

v0.0.3 SHALL keep the existing stock Claude Code automatic input routes and Delivery checks. The user guide SHALL describe missed or unexpectedly late input after a conversation switch and direct users to inspect Delivery before acting on it again.

#### Scenario: Delivery is outstanding during a conversation switch

- **WHEN** a user switches away from a conversation with outstanding Delivery
- **THEN** the guide explains that the input can be missed or can arrive after returning to the original conversation
- **AND** it points to existing commands to inspect the Delivery and continue outstanding Tasks without resending uncertain input

### Requirement: Keep reconnect checks off the fresh Message input slot

Read-only reconciliation of a Message after a Worker reconnects SHALL NOT
occupy the slot that sequences current Message input for the same pane.
Pending checks SHALL still be able to settle their original attempts.

#### Scenario: A slow recheck and fresh Messages share a window

- **WHEN** the Worker is checking an earlier Message without permission to repeat its input
- **AND** fresh Messages are available for the same window
- **THEN** the Worker can start fresh input without waiting for the earlier check
- **AND** it preserves fresh input order and accepts a matching late Receipt for the original attempt

### Requirement: Deliver a cancellation notice under its own eligibility

A cancellation notice SHALL identify its purpose, canceled Task, Member, and the destination recorded at cancellation. It SHALL be the only Delivery eligible for a canceled Task. New input SHALL require an active Team and the same verified destination. A notice SHALL NOT interrupt tools or roll back their effects.

#### Scenario: Deliver after Task cancellation

- **WHEN** the notice's recorded destination is still verified and supports direct input
- **THEN** the Worker can deliver the notice although the Task is canceled
- **AND** it uses the same input admission, correlation frame, and Receipt rules as other Deliveries

#### Scenario: The destination changed

- **WHEN** the Member's seat changed after cancellation and before notice input was admitted
- **THEN** the notice is not submitted to the replacement conversation
- **AND** authorized readers can still see the cancellation and that the destination changed

#### Scenario: The Member had no destination

- **WHEN** the canceled Task's Member has no seat that can be recorded
- **THEN** the cancellation and notice stay recorded and reads show that the notice has no destination
- **AND** later seating does not assign one

#### Scenario: Replay a notice for a seat awaiting its first conversation

- **WHEN** a cancellation notice records the Node, pane, and empty session of a seat awaiting its first conversation
- **THEN** the Team history remains readable although the notice Event does not store a window ID
- **AND** replay still requires the recorded Node, pane, and session to match the placement at cancellation

#### Scenario: The Worker does not support cancellation notices

- **WHEN** the destination's Worker does not advertise support for cancellation notices
- **THEN** the notice is deferred without input and reads identify the unsupported Worker
- **AND** the next Task for that window can still be delivered

### Requirement: Keep notice evidence independent of the canceled work

Notice registration, input, and turn start SHALL remain facts about the notice. They SHALL NOT change an earlier work Delivery's Receipts or establish that the work stopped.

#### Scenario: The notice starts a turn

- **WHEN** matching evidence shows that the cancellation notice started a turn
- **THEN** the Server records `turn_started` for that notice only
- **AND** the original work Delivery's Receipts are unchanged

#### Scenario: Notice input is unconfirmed

- **WHEN** the notice may have been submitted and no Receipt confirms it
- **THEN** its outcome remains unknown and the notice is neither submitted again nor moved to another route
- **AND** the Server settles the expired input under the existing automatic rule

### Requirement: Render a cancellation as a notice rather than new work

The Worker SHALL render a cancellation notice with the canceled Task, any supplied reason, the Task history command, and its Delivery frame. It SHALL say that no further work or Report is requested for that Task, that authorized replacement work is unaffected, and that the notice does not stop running tools. It SHALL omit the Result instruction used for work.

#### Scenario: The agent reads a cancellation notice

- **WHEN** the agent receives the cancellation input
- **THEN** the text identifies the canceled Task and points to `azami task list --all`
- **AND** any supplied reason is unchanged while the surrounding guidance uses the presentation language
