## ADDED Requirements

### Requirement: Deliver a Task to a live owned Codex conversation

Azami SHALL require a negotiated Worker capability and a matching
capability from the verified owner of the exact live launch and revision
for automatic Task Delivery. It SHALL apply both at reservation and
recovery and recheck them at input admission for the current placement.
The owner SHALL send to the exact thread on its verified connection.

#### Scenario: Deliver the first Task without human input

- **GIVEN** an eligible idle owned Codex conversation seated as a Member before its first prompt
- **WHEN** the coordinator assigns a Task to that Member
- **THEN** the Delivery starts one turn without a prompt or per-Task action from the user
- **AND** the conversation can read the Task and submit a Result through the existing owned tools

#### Scenario: Check the local interaction at the first write boundary

- **WHEN** automatic input waits for write readiness
- **THEN** the owner handles ready local input, provider requests and withdrawal before it attempts the first write
- **AND** it rechecks ownership, idle state and the original suspend-aware deadline at the write boundary
- **AND** it preserves a draft, active turn or pending approval and defers through the existing Delivery lifecycle

#### Scenario: Receive forward Delete from the terminal

- **WHEN** the console receives forward Delete with no modifier or only Control
- **THEN** it exits if the editor is inactive and no human prompt is pending
- **AND** it keeps the draft or pending prompt and stays open otherwise
- **AND** a key with no action does not print another copy of the current guidance

#### Scenario: Order a placement change against admission

- **WHEN** cancellation, reassignment or withdrawal is ordered before input admission
- **THEN** Azami refuses the old attempt
- **AND** a later remote change leaves any unobserved portion of an existing permit bounded by its original deadline
- **AND** locally observed loss before writing prevents submission

#### Scenario: Replace the owner or Worker generation

- **WHEN** the current generation or launch lacks either positive capability, including a replacement with the same thread ID
- **THEN** the target stays manual, holds no retained offer capacity for the attempt, and receives no permit

### Requirement: Confirm the owned turn and preserve uncertain outcomes

The owner SHALL consume each admission at most once or close it with
verified non-submission. The permit SHALL bound frame submission. A
separate deadline SHALL bound correlation. Only an accepted response
and matching notification for the admitted request, turn and thread
SHALL establish a Receipt. Preserve correlation through turn completion
or interruption and preserve normal human approval.

#### Scenario: Record correlated evidence once

- **WHEN** the matching response and notification arrive in either order
- **THEN** Azami durably records one turn-start Receipt with owned-provider provenance
- **AND** neither a duplicate permit nor a lost ACK authorizes a second provider input

#### Scenario: Expire the permit during an incomplete write

- **WHEN** the permit expires or the stream loses authority with a partially written or possibly partial frame
- **THEN** Azami closes that stream and retains an unknown outcome without repeating the frame
- **AND** only verified non-submission can qualify for existing successor recovery

#### Scenario: Correlate after a complete write and permit expiry

- **GIVEN** the owner wrote the complete frame within the permit
- **WHEN** the permit expires before both evidence frames have arrived
- **THEN** the owner keeps the live stream and normal human controls available through the separate correlation deadline
- **AND** a matching frame received by that deadline can complete one Receipt
- **AND** if proof is incomplete at that deadline or lost on disconnect, the outcome stays unknown without a new input attempt

#### Scenario: Reconcile evidence on a new uploading generation

- **WHEN** a current authenticated Worker uploads spooled evidence for an earlier admitted input
- **THEN** Azami verifies the original Delivery, Bind, admission ID and generation, placement, evidence route and Receipt Command ID against the original Ledger
- **AND** a replay adds no second Receipt and grants no new input authority
- **AND** hook evidence cannot prove owned input, and owned evidence cannot prove hook-based input

### Requirement: Deliver ordinary Messages to the exact owned Codex conversation

Azami SHALL deliver ordinary Messages through the same verified owner
exchange used for Tasks, with a separately negotiated Message capability.
The Server and Worker SHALL bind the attempt to the current placement,
window, owned launch/session and connection generation. The owner SHALL
submit only to its current verified provider thread, within the original
deadline. The Windows owned path SHALL meet the same contract through its
existing verified named pipe.

#### Scenario: Deliver to a working owned conversation

- **GIVEN** a seated owned Codex on a regular steerable turn is waiting on the model
- **WHEN** a separate seated sender writes a Message to that Member
- **THEN** the owner submits the complete Message during that turn, with its exact expected turn ID and without human input
- **AND** the provider consumes the complete body once in the original turn and Azami records one Receipt for the original Message
- **AND** local draft, approval and interrupt controls remain available

#### Scenario: Deliver to an idle owned conversation

- **WHEN** a current idle owned window receives an ordinary Message
- **THEN** the Message starts one turn in that conversation without a user prompt
- **AND** its Receipt is correlated to that Message and turn

#### Scenario: Lose or replace the destination

- **WHEN** the owner, placement, window, conversation or generation changes before input
- **THEN** the old offer cannot send input to the successor or any alternate transport
- **AND** an older Worker or owner that lacks the Message capability receives no owned Message input

#### Scenario: A turn refuses steering or changes

- **WHEN** the provider proves the Message was not accepted
- **THEN** the original Message can wait for the same verified conversation under the existing retry rules
- **AND** a pending approval is neither answered nor interrupted by the Message

#### Scenario: Lose evidence after a possible submission

- **WHEN** input may have been accepted but matching consumption evidence is unavailable
- **THEN** Azami keeps the outcome unknown and checks only that original attempt
- **AND** neither a steer acknowledgment alone nor unrelated activity can complete the Receipt or authorize another input

#{marker}

Azami SHALL preserve eligible stock and other native routes through
qualification of automatic owned Codex Task Delivery, same-Task Messages,
cancellation and restart recovery. Stock retirement SHALL follow the
approved coordinator migration and role scope. An unqualified owned
target SHALL remain manual.

#### Scenario: Continue a Task after a question

- **WHEN** the assigned Member asks a question by Message and the coordinator replies
- **THEN** the reply can wake the eligible idle conversation without a human prompt
- **AND** the Member can report a Result for the original Task through its authorized scope

#### Scenario: Cancel while the conversation is busy

- **WHEN** a Task is cancelled with a reason during a turn or approval
- **THEN** the reason remains available to the Member and the coordinator can see the pending, deferred or unknown Delivery outcome
- **AND** the notice does not interrupt the turn or answer the approval

#### Scenario: Deliver the deferred cancellation once the owner is idle

- **GIVEN** a cancellation reason was deferred during a turn or a pending approval
- **WHEN** the owner becomes idle, non-submission is proven, and the notice and its authorized destination are still current
- **THEN** Azami delivers the same reason automatically without a prompt or nudge
- **AND** a stale destination is not used and a submission with unknown outcome remains in reconciliation

#### Scenario: Continue work after Worker replacement

- **WHEN** a replacement Worker verifies the same live owner and conversation
- **THEN** delivery SHALL use the current Worker generation and the same placement and thread
- **AND** an uncertain submission SHALL stay with the original attempt for Receipt settlement or read-only reconciliation

#### Scenario: Recover work after opening a fresh launch

- **WHEN** a new launch replaces the old conversation
- **THEN** it needs an authorized seat through verified same-window rebind or existing explicit seating before recovering work
- **AND** only work proven unsent can continue through the existing admission and recovery rules
