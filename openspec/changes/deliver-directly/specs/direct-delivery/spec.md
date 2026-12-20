# Direct delivery

## ADDED Requirements

### Requirement: Submit a recorded item at once

The Server SHALL push the whole body of a committed Message, Task,
cancellation, or Report to the Worker that holds the recipient's window. The
path SHALL NOT limit the send rate, cap waiting items, or expire an item before
its stored body expires.

#### Scenario: Send to a connected window

- **WHEN** a sender records an item and the recipient's Worker is connected
- **THEN** the recipient's conversation receives the whole body without reading the Server
- **AND** one outcome is recorded after the item itself

#### Scenario: An older Worker already received an offer

- **WHEN** the Server has reserved an offer on the previous route
- **THEN** the same delivery stays on that route after the Worker is replaced
- **AND** an offer on the direct route excludes a later reservation on the previous route

#### Scenario: Send while other items are waiting

- **WHEN** another window cannot receive its item
- **THEN** delivery to every other window continues

#### Scenario: Report to a coordinator

- **WHEN** a Member records a Report
- **THEN** the coordinator's conversation receives the whole body without a wait command
- **AND** a Result includes a close command on the first line

#### Scenario: Guide a coordinator waiting for Reports

- **WHEN** the coordinator can receive Reports in their conversation
- **THEN** the guidance tells them to end their turn while waiting
- **AND** the guidance keeps explicit wait available for scripts and seats without direct delivery

#### Scenario: An explicit wait overlaps automatic Report delivery

- **WHEN** the coordinator is waiting for that Task with `azami task wait`
- **THEN** the wait can return the matching Report
- **AND** the existing automatic delivery remains eligible for the coordinator's conversation

### Requirement: Fall back to the window

The Worker SHALL try the agent's native route first. When that route is
missing or refuses the input, the Worker SHALL ask the terminal host to write
the text into the window. The terminal plugin SHALL contain the whole fallback.

#### Scenario: Deliver without a native route

- **WHEN** the agent in the window has no native route and a terminal plugin is available
- **THEN** the plugin writes and submits the body in that window

#### Scenario: Deliver after the conversation changed

- **WHEN** the recipient's window now runs another conversation
- **THEN** that conversation receives the item

#### Scenario: The pane number was reused by another window

- **WHEN** the recipient's window closes and its pane number identifies a different window
- **THEN** the unrelated window receives no input
- **AND** the Message stays waiting and the sender receives one reason
- **AND** a later confirmed placement can redirect the Message to the new window

#### Scenario: A seat moves while input is queued

- **WHEN** the Server commits a move to a different window
- **THEN** it withdraws the pending offer from the original Worker
- **AND** the Worker checks the withdrawal locally before writing input

#### Scenario: An existing seat has no window identity

- **WHEN** a window reports the conversation recorded on the seat
- **THEN** the Server records the window identity and delivers directly without reseating
- **AND** until then the previous route remains available and reports its failure to the sender once

### Requirement: Tell the sender about non-delivery

An item that was not handed off SHALL stay waiting, and the sender SHALL be
told once with the reason.

#### Scenario: A recorded Task cannot reach its assignee

- **WHEN** the Server records that a Task could not be handed off
- **THEN** the coordinator receives one notice naming the Task, the reason, and the next action
- **AND** Task creation and the open Task list distinguish the saved Task from its delivery

#### Scenario: Reseating after a Task was blocked before input

- **WHEN** a placement changes and the Ledger proves that a waiting Task never reached input
- **THEN** its next offer targets the newly verified placement
- **AND** an uncertain previous input remains ineligible for automatic resubmission

#### Scenario: A verified window opens another conversation

- **WHEN** the authenticated Worker observes a new conversation at the same Node, pane, and recorded window
- **THEN** the Server SHALL record a rebind for the same Member when the Team is open and the destination is vacant
- **AND** the Member SHALL be able to read and report from the new placement using a fresh credential
- **AND** the previous placement credential SHALL remain invalid if the window returns to its earlier conversation

#### Scenario: The observed conversation cannot take the previous seat

- **WHEN** the window identity is missing or different, the Team has ended, or the destination is occupied
- **THEN** the Server SHALL leave the existing placement unchanged
- **AND** outstanding unsent Tasks in an open Team SHALL retain the existing sender notification path

#### Scenario: The window cannot receive input

- **WHEN** both routes fail
- **THEN** the sender's conversation receives a notice in its Team language
  with both seats, the original time, a bounded first-line preview, the reason,
  and what to do next
- **AND** the guidance distinguishes waiting from an unconfirmed outcome
- **AND** the item is sent again when the recipient's window returns

#### Scenario: The outcome is lost

- **WHEN** the Worker disconnects before reporting an outcome
- **THEN** the Server offers the same delivery ID after the Worker returns

#### Scenario: A Codex submission reply is lost

- **WHEN** a direct submission to a Codex thread may have been accepted
- **THEN** the Worker checks that thread's queue, history, and queue again for the delivery's client message ID or its reference in a user message
- **AND** matching evidence establishes handoff without a second submission
- **AND** one submission with the original client message ID is allowed only after two complete observations, separated by three seconds, find an empty live queue and an idle thread without matching input or a start hook
- **AND** an inconclusive read or second unconfirmed reply leaves the outcome unknown so a fresh connection can check again

#### Scenario: A submitted prompt hook is still running

- **WHEN** the delivery has left the queue but has yet to appear in the thread history
- **AND** Codex still reports the thread as active
- **THEN** the Worker records the outcome as unknown without resubmitting
- **AND** the next idle observation starts a new pair of checks, without using an earlier idle result

#### Scenario: Handoff and turn start are separate evidence

- **WHEN** the native route accepts input
- **THEN** the Message is marked handed off to the window
- **AND** the status is marked started only after a matching prompt hook
- **AND** the hook can resolve a recorded offer after the Worker reconnects

### Requirement: Show how far each item got

The sender SHALL see waiting, handed off to the window, started, or unknown.
The Message write receipt and command lookup SHALL show that stage separately
from their existing notice status. An announcement SHALL show each recipient's
stage separately.

#### Scenario: An offer loses its Worker connection

- **WHEN** a direct offer loses its Worker connection before a conclusive outcome
- **THEN** the sender sees unknown until the outcome is confirmed

#### Scenario: List sent Messages

- **WHEN** a coordinator lists sent Messages
- **THEN** each recipient of an announcement appears with its own stage

### Requirement: Reach a window while it works

A Message for a working agent SHALL reach its current turn when the agent
supports that. It SHALL NOT interrupt running tools. A Task SHALL wait for the
current turn to end.

#### Scenario: Answer a working Member

- **WHEN** a coordinator answers a Codex Member whose turn is running
- **THEN** the Member reads the whole answer at the next step of that turn, once

#### Scenario: The turn ends first

- **WHEN** Codex refuses the Message because the turn has ended
- **THEN** the Message enters the queue once

#### Scenario: The turn is interrupted

- **WHEN** Codex accepted the Message but the turn stopped before reading it
- **THEN** the Message is submitted again after the conversation becomes idle
