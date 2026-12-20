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
- **AND** an unoffered Message or a Message with a final non-submission outcome SHALL be eligible at the new placement
- **AND** an unresolved Message attempt SHALL stay with its original conversation for reconciliation
- **AND** the coordinator SHALL receive one continuation notice when the moving Member has an open Task or a waiting Message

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

#### Scenario: The previous route expires before a Message is offered

- **WHEN** the previous route expires before reserving a Message and its direct delivery is still waiting for an offer
- **THEN** the notice and sent list show that the Message is still waiting
- **AND** Azami keeps the original available for direct delivery while its body is retained
- **AND** the notice says that no resend is needed and suggests another means of contact if urgent

#### Scenario: The outcome is lost

- **WHEN** the Worker disconnects before reporting an outcome
- **THEN** the Server offers the same delivery ID after the Worker returns

#### Scenario: A local retry follows a definitive pre-input refusal

- **WHEN** a Worker retries a direct Message after a definitive pre-input refusal
- **THEN** the offer remains unresolved until the retry finishes
- **AND** if the connection is lost during the retry, the replacement only reconciles the original reference
- **AND** if the retry is definitively refused and that outcome is recorded, the next offer can submit normally
- **AND** a legacy Worker's refusal does not establish that its local retry is finished
- **AND** read-only reconciliation alone does not establish support for final refusals

#### Scenario: The recipient leaves the window of an outstanding offer

- **WHEN** a waiting Message has a direct offer and the recipient's seat leaves its window
- **THEN** the Server records the ordinary non-delivery notice in the seat change transaction
- **AND** the Server wakes delivery of the notice after commit
- **AND** a rebind to the same verified window leaves the offer without a seat-movement notice
- **AND** closing the recipient Team records the notice in the closure transaction if the sender belongs to another Team
- **AND** where input cannot be ruled out, the outcome stays unknown until positive evidence confirms it

#### Scenario: A registered window opens another conversation

- **WHEN** an enrolled Worker verifies a new conversation of the same agent kind and OS user in the original terminal
- **AND** the foreground process itself owns the observed conversation
- **AND** the terminal has no stopped process from the old conversation
- **THEN** the Server SHALL apply the existing seat rebind without requiring conversation lineage
- **AND** a later heartbeat SHALL retry a transient Ledger failure while the placement still differs
- **AND** only a Task known to be unsent SHALL receive a replacement input offer

#### Scenario: A conversation change cannot carry the seat

- **WHEN** an agent kind changes, a child reports another conversation, or the original terminal or foreground conversation cannot be verified
- **THEN** the Server SHALL keep the existing seat
- **AND** a Task notice SHALL distinguish a definitive failure before input from an unconfirmed outcome

#### Scenario: A saved start Receipt is pending when an offer returns

- **WHEN** a returning offer has the same reference as a locally saved start Receipt
- **THEN** the Worker suppresses input and leaves the original outcome to the existing Receipt forwarding path
- **AND** other offers can proceed even if the Server has yet to confirm the Receipt
- **AND** the Worker also checks for a saved Receipt before writing input, in case it arrived after the offer entered the window's queue
- **AND** the final check has a short budget and releases the pane without input if the evidence is unreadable or the check exceeds its budget
- **AND** an unreadable or timed-out final check retries the same offer locally with the original delivery reference

#### Scenario: A Codex submission reply is lost

- **WHEN** a direct submission to a Codex thread may have been accepted
- **THEN** the Worker checks that thread's queue, history, and queue again for the delivery's client message ID or its reference in a user message
- **AND** matching history or a start Receipt establishes pickup without a second submission
- **AND** the Worker SHALL keep the outcome unknown without submitting input when evidence is missing or only the queue entry matches
- **AND** a changed observation of the original window or a fresh subscription can trigger another check
- **AND** if the Codex endpoint is unavailable, its return can trigger another check on the same subscription

#### Scenario: An older Worker connects during replacement

- **WHEN** a Worker supports direct delivery without read-only reconciliation
- **THEN** the Server SHALL hold reconciliation offers for a capable Worker
- **AND** the Worker remains eligible for ordinary first offers

#### Scenario: A definitively unsent Message follows a conversation change

- **WHEN** the same window opens another conversation after a definitive pre-input refusal
- **THEN** a fresh offer for that conversation SHALL replace the older local retry

#### Scenario: A submitted prompt hook is still running

- **WHEN** the delivery has left the queue but has yet to appear in the thread history
- **AND** Codex still reports the thread as active
- **THEN** the Worker records the outcome as unknown without resubmitting

#### Scenario: Handoff and turn start are separate evidence

- **WHEN** the native route accepts input and the delivery has the required pickup evidence
- **THEN** the Message is marked handed off to the window
- **AND** the status is marked started only after a matching prompt hook
- **AND** the hook can resolve a recorded offer after the Worker reconnects

#### Scenario: Codex accepts a queue entry without a confirmed reader

- **WHEN** Codex accepts a delivery into the queue and its selected App Server did not confirm an active conversation before enqueue
- **THEN** the Worker SHALL keep pickup unconfirmed until a matching start Receipt or conversation history confirms it
- **AND** the sender's notice SHALL explain that pickup is unconfirmed and how to check the original conversation before resending
- **AND** the Worker SHALL reconcile any further offer without submitting the input again
- **AND** queue acceptance for an active conversation SHALL retain its separate queued status

### Requirement: Show how far each item got

The sender SHALL see waiting, handed off to the window, started, or unknown.
The Message write receipt and command lookup SHALL show that stage separately
from their existing notice status. An announcement SHALL show each recipient's
stage separately.

#### Scenario: An offer loses its Worker connection

- **WHEN** a direct offer loses its Worker connection before a conclusive outcome
- **THEN** the sender sees unknown until the outcome is confirmed
- **AND** the sender receives at most one notice for the same delivery with instructions to check `azami message list --sent`
- **AND** later confirmation updates the recorded stage without sending another notice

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
- **THEN** the result stays unknown until matching input evidence appears
- **AND** an idle conversation SHALL NOT cause another submission

#### Scenario: The active turn API is unavailable

- **WHEN** the local App Server explicitly refuses the paginated turn lookup
- **THEN** the Worker checks the same thread with the compatible thread read
- **AND** steers only a confirmed active turn of that thread within the existing probe deadline

#### Scenario: The read-only turn probe loses its connection

- **WHEN** the Worker detects a disconnected App Server before any input RPC
- **THEN** it reports a pre-input failure and follows the existing retry path

#### Scenario: Codex accepts a Message into its queue

- **WHEN** Codex accepts the Message into its queue
- **THEN** the sender sees that Codex accepted the queue entry
- **AND** the compatible JSON delivery stage remains `handed_off`
- **AND** a verified start supersedes the queue detail
