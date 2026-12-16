# Codex Pane Sessions

## Purpose

Let a user seat a new interactive Codex pane before its first turn and receive
an actual Task through the native runtime connection and existing Receipt.

## ADDED Requirements

### Requirement: Opt in to a verified fresh Codex pane

Azami SHALL support an explicitly chosen fresh Herdr pane with the stock
Codex TUI attached to its own private local App Server. Azami SHALL expose
the pane for seating before the first turn only after verifying that the
TUI adopted the exact live thread and can receive native input there.

#### Scenario: Seat a blank pane

- **WHEN** the user opens an opted-in pane with a verified fresh thread and selects it for a vacant Role
- **THEN** normal seating succeeds with the current binding and starts zero agent turns
- **AND** the user's terminal remains available for typing and approvals with the ordinary Codex permission settings

#### Scenario: The thread is loaded but its attachment is unverified

- **WHEN** the Worker can see a loaded thread but cannot establish that the pane's TUI adopted it
- **THEN** the pane is reported as unready and no native input is submitted

#### Scenario: Keep the existing launch path

- **WHEN** a user opens Codex without opting in or continues work in an existing pane
- **THEN** existing seating and Delivery behavior remains available
- **AND** Azami leaves the existing runtime and terminal input alone

### Requirement: Deliver the first Task through the existing native queue

Azami SHALL deliver the first real Task to the verified seated thread using
the existing Delivery identity, one-time input admission and native queue.
A queue acknowledgment SHALL remain distinct from the correlated native
hook Receipt. Azami SHALL send no terminal input on this path.

#### Scenario: The first Task is received in the seated pane

- **GIVEN** a blank pane is seated and another pane is also listening
- **WHEN** its coordinator creates an actual Task for that Member
- **THEN** the original Delivery starts one turn in the selected pane and none in the other pane
- **AND** the normal hook confirms `turn_started` for that Delivery and session
- **AND** a seated Member command from that thread succeeds for the same seat
- **AND** a user's unsent draft remains in the TUI

#### Scenario: The runtime changes before dispatch

- **WHEN** the pane is replaced, the TUI switches threads, or the owned endpoint is unavailable before submission
- **THEN** the Worker sends no input to a replaced thread, pane, or endpoint and reports the unavailable or changed target
- **AND** the Worker does not fall back to the standalone queue or pane input for the stale owned binding

#### Scenario: Enqueue may already have happened

- **WHEN** the endpoint disappears or the response is lost after input may have been accepted
- **THEN** Azami keeps the original Delivery uncertain until its existing evidence resolves it
- **AND** a retry submits no second input for that attempt

### Requirement: End ownership with the live launch

The launch owner SHALL clean up the App Server it started when its TUI
exits. Azami SHALL withdraw delivery authority on loss of the verified
attachment. Azami SHALL preserve the Task and Receipt history and use
explicit seating for a replacement.

#### Scenario: The TUI exits or the App Server dies

- **WHEN** either process in the opted-in launch exits
- **THEN** the pane's old route becomes unavailable and its existing Task and Receipt records remain readable
- **AND** reopening the transcript or reusing the old socket pathname does not restore authority

#### Scenario: The Worker restarts with a live pane

- **WHEN** the Worker restarts while the opted-in TUI and App Server remain alive
- **THEN** restarting the Worker leaves the terminal processes and the user's draft in place
- **AND** Delivery can use the same live attachment only after re-verification

### Requirement: Enable explicit Compact only with safe turn arbitration

Azami SHALL keep Compact unavailable until the runtime can arbitrate with
human-started turns without interrupting them. If enabled, only a seated
coordinator's explicit Task close request can compact the Task's current
assignee on the verified runtime. Azami SHALL report close and Compact
outcomes separately, and each close intent can submit Compact at most once.

#### Scenario: A human turn wins the race

- **WHEN** a human turn starts before Compact is admitted, including after an idle observation
- **THEN** the Compact request is refused as busy or serialized without interrupting the human turn
- **AND** Azami never submits the human draft as part of the operation

#### Scenario: The assignee is ineligible

- **WHEN** the assignee changes seats before dispatch, has another active Task or unresolved input, or lacks an eligible native runtime
- **THEN** Compact is skipped or refused and the close outcome is reported independently

#### Scenario: Close is retried after an uncertain Compact

- **WHEN** a close committed and Compact might have started but the runtime result was lost
- **THEN** the original close remains recorded and the Compact result stays uncertain until correlated completion is available
- **AND** repeating the same Command ID submits no second Compact

#### Scenario: The runtime acknowledges without completion

- **WHEN** the Compact request is acknowledged but correlated completion is absent
- **THEN** the output does not report successful compaction

### Requirement: Qualify support outside Herdr

Azami SHALL describe the initial supported launch as a Herdr workflow.
Azami SHALL claim support for another terminal only after confirming
verified seating, first Task delivery, a correlated Receipt, and a seated
command in that terminal.

#### Scenario: Only the Codex transport is demonstrated elsewhere

- **WHEN** a stock TUI attaches to its App Server in another terminal and seating or Receipt verification is missing
- **THEN** that terminal is excluded from the support claim
