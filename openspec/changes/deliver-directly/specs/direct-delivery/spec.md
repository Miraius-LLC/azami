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

#### Scenario: Reply to a Member in the same Team

- **WHEN** a Member receives a Message from another Member in the same Team
- **THEN** the conversation input and the recipient's human-readable Message lookup show a reply command with the sender's full Member ID and the receiving Team ID
- **AND** the reply selects only that Member ID and fails if the sender no longer has a seat on the Team
- **AND** the sender's own Message lookup omits the reply command

#### Scenario: The Server does not support exact Message recipients

- **WHEN** a CLI using an exact Member ID connects to a Server that does not advertise `formation.message-exact-recipient`
- **THEN** the CLI reports the unsupported operation and directs the caller to update the Server without sending a preparation or retrying with a Role selector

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

#### Scenario: The coordinator changes windows while a Report is waiting

- **WHEN** the coordinator's placement changes
- **THEN** only an unclaimed Report or one with a confirmed end before submission may move to the new placement
- **AND** a Report with a lost or uncertain input outcome retains its original reference and outcome, offers no new input, and notifies the sender that delivery is unconfirmed

#### Scenario: Guide a coordinator waiting for Reports

- **WHEN** the coordinator can receive Reports in their conversation
- **THEN** the guidance tells them to end their turn while waiting
- **AND** the guidance keeps explicit wait available for scripts and seats without direct delivery

#### Scenario: An explicit wait overlaps automatic Report delivery

- **WHEN** the coordinator is waiting for that Task with `azami task wait`
- **THEN** the wait can return the matching Report
- **AND** the existing automatic delivery remains eligible for the coordinator's conversation

### Requirement: Fall back to the window

The Worker SHALL use a native route for agents with native Delivery support.
For an observed terminal-only agent, the Worker SHALL ask the terminal host
to submit the input. Native route failures SHALL follow the native outcome and
recovery rules.

#### Scenario: Deliver without a native route

- **WHEN** the agent in the window has no native route and a terminal plugin is available
- **THEN** the plugin writes and submits the body in that window

#### Scenario: A Claude window now runs a different conversation

- **GIVEN** a Member has a Claude placement in Herdr or an ordinary terminal
- **WHEN** the observed conversation differs from the placement or the placement identifies only the TTY
- **THEN** the Server SHALL NOT publish a body-bearing direct offer to that conversation
- **AND** a stale offer SHALL leave the selected socket untouched
- **AND** a verified new placement can authorize a later offer

#### Scenario: A Report or notice waits for the recipient's placement

- **WHEN** the current observation reports a different conversation from the recipient's placement
- **THEN** the Server SHALL withhold the body of the Report or delivery notice until the conversation is verified by the placement

#### Scenario: The pane number was reused by another window

- **WHEN** the recipient's window closes and its pane number identifies a different window
- **THEN** the unrelated window receives no input
- **AND** the Message stays waiting and the sender receives one reason
- **AND** a later confirmed placement can redirect the Message to the new window

#### Scenario: A seat moves while input is queued

- **WHEN** the Server commits a move to a different window
- **THEN** it withdraws the pending offer from the original Worker
- **AND** the Worker checks the withdrawal locally before writing input

#### Scenario: An earlier outcome arrives after reseating in the same window

- **WHEN** the seat is rebound to another conversation in the same window and an outcome for the earlier offer arrives
- **THEN** the earlier outcome does not settle the replacement offer

#### Scenario: A late refusal confirms a Message never entered a retired seat

- **WHEN** the recipient's seat is removed or moved to a different conversation while input is unconfirmed
- **AND** the current Worker reports a definitive refusal for the exact original input offer
- **THEN** the sender sees that the Message was not delivered and the same Message is never offered to the replacement conversation
- **AND** any existing failure notice keeps the same identity

#### Scenario: A Member is removed after the Worker has already confirmed no input

- **WHEN** the recipient's seat is removed after a Worker has confirmed the Message never reached input
- **THEN** the sender sees that the Message was not delivered

#### Scenario: The Worker cannot observe an agent before any input

- **WHEN** the Worker cannot identify the agent on a fresh offer to a current seat and has made no input
- **THEN** it ends the offer and reports the refusal to the Server
- **AND** the Server waits at least 250 ms before offering that Message again and checks the current seat and conversation at the new offer
- **AND** a later observation allows the Server to offer the Message once to the current eligible seat
- **AND** a removed seat receives no further offer

#### Scenario: An unoffered Message loses its seat

- **WHEN** Member removal or Team closure removes the recipient's seat before any offer
- **THEN** the seating transaction records that the Message was not delivered
- **AND** a temporary absence with the seat still present leaves the Message waiting

#### Scenario: An existing seat has no window identity

- **WHEN** a window reports the conversation recorded on the seat
- **THEN** the Server records the window identity and delivers directly without reseating
- **AND** until then the previous route remains available and reports its failure to the sender once

#### Scenario: Claude clears its conversation in the same terminal

- **WHEN** the Worker verifies a different Claude conversation in the same terminal and the same process instance
- **THEN** the Server rebinds the existing seat and offers waiting work to the newly verified conversation
- **AND** an offer for the old conversation cannot enter the new one
- **AND** the Worker reports a definitive refusal for the old offer, allowing the Server to offer it after rebinding without issuing a failure notice for the conversation change
- **AND** a start Receipt can confirm the original offer only with the conversation ID stored for that offer

### Requirement: Tell the sender about non-delivery

An item that was not handed off SHALL stay waiting, and the sender SHALL be
told once with the reason.

#### Scenario: A recorded Task cannot reach its assignee

- **WHEN** a Task is blocked by a confirmed delivery failure
- **THEN** the coordinator SHALL receive at most one notice naming the Task, the current reason, and the next action
- **AND** the Server SHALL skip the notice if the Task is closed or delivery recovers before the claim
- **AND** temporary capacity, observation, and connection gaps SHALL remain waiting without a failure notice
- **AND** Task creation and the open Task list SHALL distinguish the saved Task from its delivery

#### Scenario: Reseating after a Task was deferred before input

- **WHEN** a placement changes and the Ledger proves that a waiting Task was deferred before input admission
- **THEN** the existing recovery check SHALL verify the new placement before the successor is offered
- **AND** an uncertain previous input SHALL remain ineligible for automatic resubmission

#### Scenario: A verified window opens another conversation

- **WHEN** the authenticated Worker observes a new conversation at the same Node, pane, and recorded window
- **THEN** the Server SHALL record a rebind for the same Member when the Team is open and the destination is vacant
- **AND** the Member SHALL be able to read and report from the new placement using a fresh credential
- **AND** the previous placement credential SHALL remain invalid if the window returns to its earlier conversation
- **AND** an unoffered Message or a Message with a final non-submission outcome SHALL be eligible at the new placement
- **AND** an unresolved Message attempt SHALL stay with its original conversation for reconciliation
- **AND** the coordinator SHALL receive one continuation notice when the moving Member has an open Task or a waiting Message
- **AND** an owned Codex destination SHALL also satisfy the closed-launch match below

#### Scenario: An owned Codex launch is reopened in its verified window

- **WHEN** the authenticated Worker verifies a new owned Codex launch and reports which previously verified launch ended at that Node, pane and recorded window
- **THEN** the Server writer SHALL match the ended launch ID, previous placement and window for each eligible Member and check the current generation and revision under the Node gate
- **AND** only seats of the named ended launch SHALL move, using the owned route's recovery rules
- **AND** a Message proven unsent SHALL be eligible at the new placement, while an uncertain previous attempt remains in reconciliation
- **AND** a different window, relay EOF, missing observation or failed process lookup SHALL NOT establish that the previous launch ended

#### Scenario: The observed conversation cannot take the previous seat

- **WHEN** the window identity is missing or different, the Team has ended, or the destination is occupied
- **THEN** the Server SHALL leave the existing placement unchanged
- **AND** outstanding Tasks in an open Team SHALL use the existing coordinator notice when the conversation changes and the seat cannot move

#### Scenario: The window cannot receive input

- **WHEN** both routes fail
- **THEN** the sender's conversation receives a notice in its Team language
  with both seats, the original time, a bounded first-line preview, the reason,
  and what to do next
- **AND** the guidance distinguishes waiting from an unconfirmed outcome
- **AND** the item is sent again when the recipient's window returns

#### Scenario: The previous route expires before a Message is offered

- **WHEN** a sender records an item for a window that is not connected
- **THEN** the write receipt says that the item is waiting
- **AND** the item is sent when the window returns

#### Scenario: A duplicate observation disappears

- **WHEN** two panes temporarily report the same window ID for a waiting item
- **THEN** the item stays waiting while the window match is ambiguous
- **AND** removing the duplicate wakes the original item when the surviving pane is unchanged
- **AND** the item is offered once to the surviving window without a resend or reconnection
- **AND** reusing the pane address with a different window and conversation does not wake that item
- **AND** a verified return of the same conversation can restore the window under the member session recovery rules

#### Scenario: A Message was offered before its window was restored

- **WHEN** a different window is verified for the same conversation
- **THEN** a prior offer can be submitted in the restored window only when existing evidence confirms that no input reached the old window
- **AND** if the old offer remains unconfirmed, the sender receives the existing outcome-unknown notice and the Message body is not submitted again
- **AND** genuine late evidence remains associated with the original offer
- **AND** a late handoff acknowledgment with the original live offer reference can settle the Message and withdraw its notice when the placement and conversation are unchanged

#### Scenario: A published window observation outlives its request

- **WHEN** the Server publishes a current window observation but the request ends before the seat update
- **THEN** a later Worker heartbeat can restore the seat from the same current observation and resume pending delivery

#### Scenario: A temporary failure ends in the same window

- **WHEN** both routes fail and the window later accepts input without changing
- **THEN** the Worker submits the waiting item without a new observation or reconnection
- **AND** later items for that window were not held back

#### Scenario: The window closes before the turn starts

- **WHEN** an item was handed off to an agent that reports turns, and its window closes first
- **THEN** the item waits and is sent again when the Member's window returns

#### Scenario: Cancel an unsent Task

- **WHEN** a Task is canceled before it is handed off
- **THEN** the Member receives neither the Task nor its cancellation
- **WHEN** the previous route expires before reserving a Message and its direct delivery is still waiting for an offer
- **THEN** the notice and sent list show that the Message is still waiting
- **AND** Azami keeps the original available for direct delivery while its body is retained
- **AND** the notice says that no resend is needed and suggests another means of contact if urgent

#### Scenario: The outcome is lost

- **WHEN** the Worker disconnects before reporting an outcome
- **THEN** the Server offers the same delivery ID after the Worker returns

#### Scenario: A Codex Message expires while the input outcome is unknown

- **WHEN** the Worker reports an unknown outcome on the Codex route
- **THEN** it indicates whether the same subscription will continue to check the original offer
- **AND** expiry stops new body offers and permits the existing read-only check to report its result
- **AND** once the Worker reports that this check has ended, the Server can discard the expired offer while retaining the unknown outcome
- **AND** if the Worker stops a continuing check because the window closed, it reports the end using the original offer reference
- **AND** removing a direct offer from a live subscription reports its end even if no earlier outcome was sent, preserving definite non-submission evidence when available
- **AND** if an older Worker omits the indication, the Server preserves the existing behavior for an unknown Codex outcome

#### Scenario: The recipient stays unavailable until the body expires

- **WHEN** the Server sweeps the body of a waiting Report or regular direct Message
- **THEN** it records the existing non-delivery notice for the sending Member in the same transaction as the body deletion
- **AND** it wakes the sender's delivery after commit and keeps the notice readable without the original body
- **AND** an existing notice for the same delivery is reused without a second delivery
- **AND** a notice preserves uncertainty if the recipient may have started reading the original
- **AND** the Report recording acknowledgement tells the sender that automatic delivery may still be waiting

#### Scenario: An offer outlasts the input settlement window

- **WHEN** a registered direct offer remains past its body deadline by more than a Worker connection lease plus one direct delivery attempt budget
- **THEN** the Server SHALL discard the registration on the Worker's next heartbeat
- **AND** discarding the registration SHALL leave the recorded outcome alone and SHALL NOT offer the body again
- **AND** if the Server reports that the offer is unavailable, the Worker SHALL stop retrying that reconciliation and keep the subscription open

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

#### Scenario: A Task failure notice remains pending during a coordinator change

- **WHEN** the coordinator changes while a Task failure notice is waiting
- **THEN** the seat change SHALL move the waiting notice and invalidate its former offer
- **AND** dispatch SHALL suppress the notice if the Task is closed or the failure has been superseded
- **AND** when the Worker changes and the same notice may already have been submitted, the replacement SHALL check for evidence without submitting it again
#### Scenario: A registered window opens another conversation

- **WHEN** an enrolled Worker verifies a new conversation of the same agent kind and OS user in the original terminal
- **AND** the foreground process itself owns the observed conversation
- **AND** the terminal has no stopped process from the old conversation
- **THEN** the Server SHALL apply the existing seat rebind without requiring conversation lineage
- **AND** a later heartbeat SHALL retry a transient Ledger failure while the placement still differs
- **AND** only a Task known to be unsent SHALL receive a replacement input offer

#### Scenario: A terminal moves to a different pane

- **WHEN** the same terminal moves to a different pane and the observed conversation still matches the seat
- **THEN** direct Message delivery can follow the terminal
- **AND** if the observed conversation has also changed, the Server waits for a seat rebind before offering a Message body to that conversation
- **AND** a Message with unconfirmed input remains bound to the conversation of its original offer

#### Scenario: Herdr has not reported the current Codex conversation

- **WHEN** the Herdr pane has a stable window and gives no conversation ID
- **THEN** the Worker may identify a single foreground Codex conversation using the same OS user, PID and process generation, current terminal, and one open append-only rollout
- **AND** the input route verifies that conversation again before input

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
- **AND** the Worker SHALL keep the offer unresolved without submitting input when only the queue entry matches
- **AND** for a Message, the Worker SHALL check once before reporting a missing write reply as unknown
- **AND** a changed observation of the original window or a fresh subscription can trigger another check
- **AND** if the Codex endpoint is unavailable, its return can trigger another check on the same subscription

#### Scenario: A Worker reconnects before observing the recipient

- **WHEN** the current Worker generation has not supplied a current observation or reports the original window without a verified conversation
- **THEN** the Server SHALL wait for a current observation with a verified conversation before offering input
- **AND** the Server SHALL withhold missing-window notices until a current observation shows the window is absent

#### Scenario: The deployment moves to v0.0.3

- **WHEN** the deployment moves to v0.0.3
- **THEN** direct delivery SHALL use matching Server, Worker, and CLI builds under the v0.0.3 cutover procedure
- **AND** a reconciliation offer SHALL wait for a Worker that supports read-only reconciliation

#### Scenario: A definitively unsent Message follows a conversation change

- **WHEN** the same window opens another conversation after a definitive pre-input refusal
- **THEN** a fresh offer for that conversation SHALL replace the older local retry

#### Scenario: A submitted prompt hook is still running

- **WHEN** the delivery has left the queue but has yet to appear in the thread history
- **AND** Codex still reports the thread as active
- **THEN** the Worker leaves the Message offer unresolved and checks again without sending a notice or resubmitting

#### Scenario: Handoff and turn start are separate evidence

- **WHEN** the native route accepts input and the delivery has the required pickup evidence
- **THEN** the Message is marked handed off to the window
- **AND** the status is marked started only after a matching prompt hook
- **AND** the hook can resolve a recorded offer after the Worker reconnects

#### Scenario: Codex accepts a Message into its queue

- **WHEN** Codex accepts a Message into the queue
- **THEN** the Worker SHALL reconcile the original offer without submitting the input again
- **AND** the sent list SHALL show that a confirmed queue entry is waiting for the conversation to start reading it, including after an earlier unknown outcome for the same offer
- **AND** the Worker SHALL withhold the unknown notice while the queue contains the Message or the conversation remains active
- **AND** a matching start Receipt or conversation history confirms pickup

#### Scenario: The Worker can no longer confirm queued Message pickup

- **WHEN** the original conversation is idle with no matching queue or history entry, or the Worker can no longer verify the original window or Codex endpoint
- **THEN** the sender receives at most one unknown notice for that delivery with instructions to check its current stage before resending
- **AND** a late matching start Receipt updates the original Message to started without resubmitting the input

#### Scenario: Codex accepts a Report into its queue

- **WHEN** Codex accepts a Progress or Result Report into its queue
- **THEN** the Worker SHALL reconcile the original offer without submitting the body again
- **AND** the Server SHALL withhold the unconfirmed delivery notice while the Worker is checking pickup
- **AND** confirmation of pickup SHALL settle the original offer without notifying the sender of a failure
- **AND** if reconciliation ends without confirming pickup within the existing bounds, the sender SHALL receive at most one unconfirmed delivery notice

#### Scenario: Codex queues other input for an active conversation

- **WHEN** Codex accepts other direct input into the queue after confirming an active conversation
- **THEN** queue acceptance SHALL retain its separate queued status

#### Scenario: The selected Codex App Server reports the thread as unloaded

- **WHEN** the exact destination thread is unloaded before queue input
- **THEN** the Worker SHALL keep the delivery waiting in Azami without enqueuing it
- **AND** the Worker SHALL end the offer as a definitive refusal before input
- **AND** the existing heartbeat SHALL ask for a read-only check while a Message is waiting
- **AND** the Server SHALL create the existing notice only after another explicit unloaded result
- **AND** a loaded result SHALL trigger a fresh Server offer before the Worker attempts input
- **AND** the Worker SHALL leave resuming the thread to the recipient's Codex client

#### Scenario: Before-input evidence reaches the Server after a window observation disappears

- **WHEN** an authenticated Worker definitively ends a Message input offer before submitting input, and identifies the same live offer by its reference and placement
- **THEN** the Server SHALL replace uncertainty inferred solely from the missing observation with confirmed non-submission
- **AND** the original Message SHALL become eligible for input when the same seated conversation is verified again
- **AND** a refusal from a read-only offer SHALL NOT resolve uncertainty
- **AND** a refusal SHALL NOT erase a queue acceptance, start Receipt, or uncertainty reported by a Worker

#### Scenario: A held closure notice reaches the original conversation

- **WHEN** a Team's closure notice is held before input and its original Codex conversation becomes available before the notice expires
- **THEN** the Server SHALL check the frozen destination on the existing Worker heartbeat and reoffer the original notice only to that Node, window, conversation, and placement
- **AND** ordinary Messages to the retired seat SHALL remain ineligible for input

#### Scenario: A Message or closure notice cannot identify the agent before input

- **WHEN** a fresh Message or closure notice cannot identify the agent at its destination
- **THEN** the Worker SHALL report definitive non-submission for the original offer
- **AND** the Server SHALL wait at least 250 ms before its first retry and revalidate the current seat or frozen closure destination before offering the original delivery
- **AND** after another such refusal, the existing Worker heartbeat SHALL allow another offer only within five minutes of the first refusal, while the delivery remains unexpired and its destination still matches
- **AND** after that interval, the Message SHALL stay pending and remain eligible for ordinary recovery when its observation or Worker connection changes
- **AND** an accepted or uncertain input SHALL NOT be submitted again by this recovery

### Requirement: Show how far each item got

The sender SHALL see waiting, handed off to the window, started, or unknown.
The Message write receipt and command lookup SHALL show that stage separately
from their existing notice status. An announcement SHALL show each recipient's
stage separately.

#### Scenario: An offer loses its Worker connection

- **WHEN** a direct offer loses its Worker connection before a conclusive outcome
- **THEN** the sender sees unknown until the outcome is confirmed
- **AND** the sender receives at most one notice for the same delivery with instructions to check `azami message list`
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

- **WHEN** Codex accepts the Message into its queue after an active conversation was confirmed
- **THEN** the sender sees that Codex accepted the queue entry
- **AND** the compatible JSON delivery stage remains `handed_off`
- **AND** a verified start supersedes the queue detail
