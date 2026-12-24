# Team messages

## MODIFIED Requirements

### Requirement: Address one recipient from a verified seat

A direct `message write` SHALL require one explicit destination and a current
verified Member. The `--command-id` form SHALL only reconcile a prior write
and SHALL reject a destination or supplied body. The sender's Team SHALL be selected from their verified seats and
default to their sole eligible Team. The Server SHALL resolve the destination
in the sender's authorized scope and verify both endpoints at commit.

#### Scenario: Address a Member in the same Team

- **WHEN** a seated Member addresses the coordinator or another seated Member by ID in their active Team
- **THEN** the Server addresses the Message to the selected seat
- **AND** the Message grants no permission and creates no Task or obligation to reply

#### Scenario: Address the sender's own seat by ID

- **WHEN** a Member addresses their own Member ID
- **THEN** the Server allows the existing coordinator self-address and refuses an ordinary Member self-address

#### Scenario: Discover Message recipients in an explicitly selected Team

- **WHEN** a verified Member runs `member list TEAM` for their own active Team
- **THEN** JSON and terminal output identify the current seated Member IDs usable as Message recipients
- **AND** the list omits the sender when self-address is unavailable
- **AND** it discloses no Role, Node, pane, Task, or details about other Teams

#### Scenario: Reach a coordinator on another machine

- **WHEN** a current coordinator explicitly addresses another active Team in the same Server and Operator by name or immutable Team ID
- **THEN** the Server addresses that Team's current coordinator regardless of Node

#### Scenario: Refuse an unavailable or unauthorized address

- **WHEN** an address is missing, foreign, inactive, or outside the sender's authorized scope
- **THEN** the Server refuses without a Message or a notice and uses the same outward failure for hidden and absent targets
- **AND** when the CLI refuses a Team-addressed send, it explains that Members can message their own Team and offers a command to contact their own coordinator
- **AND** an ambiguous source seat stops before dispatch and the CLI never substitutes Operator credentials

#### Scenario: The preparation response does not reach the sender

- **WHEN** the CLI does not receive the preparation response for a fresh send
- **THEN** it may prepare again within the original invocation deadline and use the destination resolved by the new preparation

#### Scenario: Destination changes after the preparation response reaches the sender

- **WHEN** the CLI has received the preparation it will use for Submit, and a name is released or reassigned or the selected Member's placement or coordinator authority changes before commit
- **THEN** Submit and any retry reject the stale preparation without choosing a replacement, including when the same Team reacquires the name or a Member returns to the same placement
- **AND** reconciliation uses the original Command ID and reports the original endpoints if the Message was already committed

### Requirement: Store and reconcile a single write outcome

A successful direct write SHALL atomically record one Message, private body, durable
recipient visibility, and the notice disposition. The Command ID SHALL bind
the immutable endpoints and the original intent. A confirmed direct outcome SHALL
identify the Message and endpoints without returning its body. The Server
SHALL bound the acceptance window for each prepared attempt and serialize
closure with submission so a delayed submission cannot reopen a preparation.

#### Scenario: Check a notice after recording a Message

- **WHEN** a Message write or lookup confirms a recorded Message
- **THEN** human output SHALL show the exact read-only lookup command for the sender
- **AND** JSON output SHALL include the Command ID

#### Scenario: Recover after a lost response

- **WHEN** the original authorized actor reconciles the command under the same Command ID
- **THEN** the CLI returns the authorized committed outcome, endpoint IDs, and current durable notice states from the same snapshot
- **AND** reconciliation cannot append a Message or enqueue another notice

#### Scenario: Read or look up a Message through shared Formation entry

- **WHEN** an uninterrupted authorized caller reads a Message or explicitly looks up a Command ID
- **THEN** the CLI SHALL use Prepare and Execute on one transport
- **AND** preparation SHALL bind the read intent without returning a body or receipt
- **AND** execution SHALL authorize the read in its storage snapshot and SHALL NOT submit a Message

#### Scenario: An authorized Message read finds no result

- **WHEN** Execute matches a one-shot prepared read or lookup and the read returns an error
- **THEN** Execute SHALL check the proof's expiry and consume it before returning that error

#### Scenario: Send through shared Formation entry

- **WHEN** an uninterrupted authorized caller sends a Message
- **THEN** Prepare SHALL select the source and reserve the Command ID under one writer transaction and roll back if proof cannot be issued
- **AND** Execute on the same transport SHALL consume proof at the writer authorization boundary before submitting the Message
- **AND** the shared request envelope SHALL allow a 64 KiB Report and the Message body SHALL be limited to 16 KiB

#### Scenario: Renew a known Command ID following replacement

- **WHEN** the CLI has received the prepared ID and the outcome is uncertain
- **THEN** it SHALL look up the same ID and SHALL NOT request a fresh reservation
- **AND** within that original send, after a pending lookup, renewed proof SHALL use only the existing row and SHALL permit at most one resubmission of the same body and ID within the original deadline

#### Scenario: The notice changes after the write returns

- **WHEN** the original authorized actor looks up a recorded Message whose notice has since expired or been suppressed
- **THEN** the result reports the Message as recorded and the present notice state separately
- **AND** the CLI explains that the authorized recipient can use `azami message read` within the body's retention period
- **AND** the CLI explains that the recipient can still read the recorded Message until body retention ends when the notice expires

#### Scenario: Reuse a command with a different intent

- **WHEN** a submission reuses the Command ID with a different body or pinned recipient
- **THEN** the Server refuses without writing
- **AND** submission does not expose a foreign receipt or authorize another recorded write

#### Scenario: Lose a submission or lose the response after rollback

- **WHEN** a prepared submission never arrives or rolls back and the Server closes and removes the preparation without a committed receipt
- **THEN** a late submission under the same Command ID cannot write
- **AND** authorized lookup of the full server-generated Command ID confirms that the Message was not recorded

#### Scenario: Find no conclusive receipt

- **WHEN** lookup sees an open preparation
- **THEN** it reports a pending outcome and offers only the same lookup

#### Scenario: Confirm that a Message was not recorded

- **WHEN** an authorized lookup of a full server-generated Command ID finds no record of the write and no open preparation under the writer fence
- **THEN** the Server closes any matching expired preparation before returning `message_not_recorded`
- **AND** the CLI reports that it is safe to send again with a fresh Command ID without issuing an automatic send
- **AND** if an earlier writer commits before the lookup acquires the fence, the lookup returns the recorded outcome under that sender's authority

#### Scenario: Look up an unavailable outcome

- **WHEN** lookup cannot verify the original sender, record type, or absence of a committed write
- **THEN** it reports the outcome as unavailable, makes clear that a commit remains possible, and ends automatic recovery
- **AND** it tells the caller to confirm with the intended recipient through an existing authorized channel before deciding whether to send again and offers no resend command

#### Scenario: Supply write input with the lookup form

- **WHEN** the caller supplies a destination or body with `--command-id`
- **THEN** the CLI rejects the combination before submitting or consuming the body
- **AND** the diagnostic explains how to send without the flag and how to look up the original Command ID with null-device standard input

#### Scenario: Execute ends with a terminal refusal

- **WHEN** Execute must refuse a prepared write after submission begins, including when the existing deadline is reached
- **THEN** the Server rolls back the submission writes and commits preparation closure under the same writer fence before it confirms zero recorded
- **AND** a delayed Submit using the same ID cannot commit after a confirmed refusal
- **AND** if closure or the commit outcome is uncertain, the CLI reports an unknown outcome and gives the same-ID read-only lookup

### Requirement: Send an optional native pointer with verified admission

The Server and Worker SHALL reuse verified native Delivery and Receipt handling
for Message notices. The notice SHALL identify the recorded sender and give one
scoped `message read` command with the Message ID. Admission SHALL recheck the
pinned recipient, placement, authority and Node generation.

#### Scenario: Read a notice during a Task

- **WHEN** the Worker renders a direct Message notice
- **THEN** it puts the read command on its own line and tells the recipient to continue their Task unless the Message changes it, reply by Message when needed, and use Task Results for work outcomes

#### Scenario: Lose the native route or change the destination

- **WHEN** the recorded recipient loses the verified native route or their captured placement changes before admission
- **THEN** no notice is submitted to another endpoint and the Message remains recorded
- **AND** while the route is temporarily unavailable before binding, the Server backs off and offers the same Delivery again within its original deadline, even on the same Worker connection. An invalidated pinned endpoint suppresses the notice.

#### Scenario: Overflow the Worker notice slot before native input

- **WHEN** a reserved notice exceeds the connected Worker’s pending notice slot before input starts
- **THEN** the Worker reports capacity for that attempt and the Server may reoffer the same Delivery on the same connection within its original deadline
- **AND** an attempt that may already have sent native input is ineligible for that retry

#### Scenario: Lose the observation just after a notice is reserved

- **WHEN** the Server commits the notice reservation and then detects that the binding observation changed before dispatch
- **THEN** it schedules a retry for the unpublished notice on the current generation without interrupting other Deliveries
- **AND** when retry scheduling cannot be confirmed, the stream fails so a replacement generation can recover the same Delivery ID
- **AND** an ineligible notice is skipped, and a prior input admission still prevents reoffering it

#### Scenario: Lose confirmation after possible input

- **WHEN** native input could have been submitted and confirmation is missing
- **THEN** the outcome stays uncertain until evidence resolves it
- **AND** the system neither repeats the native input nor types through the terminal as a fallback

#### Scenario: A native notice is missed

- **WHEN** a Message is recorded and its notice is deferred, skipped, expired, suppressed or uncertain
- **THEN** send and lookup report the recorded Message and its notice outcome separately
- **AND** the result does not represent the notice as a read receipt or prompt the sender to resend
- **AND** the recipient can still read the private Message within the existing body retention period
