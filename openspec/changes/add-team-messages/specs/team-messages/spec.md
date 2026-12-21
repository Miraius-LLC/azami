# Team messages

## Purpose

Give seated Members a private way to exchange durable correspondence and
receive native notices within one Azami Server and Operator.

## ADDED Requirements

### Requirement: Address one recipient from a verified seat

A new `message write` SHALL require one explicit destination and a current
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

- **WHEN** a verified Member runs `member list --team TEAM` for their own active Team
- **THEN** JSON and terminal output identify the current seated Member IDs usable as Message recipients
- **AND** the list omits the sender when self-address is unavailable
- **AND** it discloses no Role, Node, pane, Task, or details about other Teams

#### Scenario: Reach a coordinator on another machine

- **WHEN** a current coordinator explicitly addresses another active Team in the same Server and Operator by name or immutable Team ID
- **THEN** the Server addresses that Team's current coordinator regardless of Node

#### Scenario: A seated Member needs a coordinator to relay a Message

- **WHEN** a seated sender without the coordinator Role starts a fresh Message addressed to a different Team by ID or name
- **THEN** Prepare returns Connect `FailedPrecondition` with code `message_cross_team_coordinator_required` before resolving the destination, with the same refusal regardless of its existence or state
- **AND** a CLI that recognizes this code exits 5 with `retry_safe: false` and offers `azami message write coordinator` scoped to the selected source Team when explicitly supplied
- **AND** the exit value and relay guidance require a CLI that recognizes the code. Older CLI builds report `client_server_error_unknown` with exit 14 and stop at Prepare

#### Scenario: Refuse an unavailable or unauthorized address

- **WHEN** an address is missing, foreign, inactive, or outside the sender's authorized scope
- **THEN** the Server refuses without a Message or a notice and uses the same outward failure for hidden and absent targets
- **AND** when the CLI cannot identify a matching recipient in an explicitly selected sender Team, it keeps the guidance to contact the sender's coordinator for a refused Team-addressed send
- **AND** an ambiguous source seat stops before dispatch and the CLI never substitutes Operator credentials

#### Scenario: Correct a bare same-Team recipient

- **WHEN** a fresh send supplies an explicit sender Team and a bare destination that fails Team resolution or Team selector validation
- **AND** the authorized recipient list for that Team contains the destination as an exact Member ID or an unambiguous Role
- **THEN** the CLI keeps the refusal and offers the matching explicit `message write member` command
- **AND** the CLI does not submit the Message to that Member automatically
- **AND** a Team selector validation error explains the destination syntax

#### Scenario: The preparation response does not reach the sender

- **WHEN** the CLI does not receive the preparation response for a fresh send
- **THEN** it may prepare again within the original invocation deadline and use the destination resolved by the new preparation

#### Scenario: Destination changes after the preparation response reaches the sender

- **WHEN** the CLI has received the preparation it will use for Submit, and a name is released or reassigned or the selected Member's placement or coordinator authority changes before commit
- **THEN** Submit and any retry reject the stale preparation without choosing a replacement, including when the same Team reacquires the name or a Member returns to the same placement
- **AND** reconciliation uses the original Command ID and reports the original endpoints if the Message was already committed

### Requirement: Store and reconcile a single write outcome

A successful write SHALL atomically record one Message, private body, durable
recipient visibility, and the notice disposition. The Command ID SHALL bind
both immutable endpoints and the original intent. A confirmed outcome SHALL
identify the Message and endpoints without returning its body. The Server
SHALL bound the acceptance window for each prepared attempt and serialize
closure with submission so a delayed submission cannot reopen a preparation.

#### Scenario: Check a notice after recording a Message

- **WHEN** a Message write or lookup confirms a recorded Message
- **THEN** human output SHALL show the exact read-only lookup command for the sender
- **AND** JSON output SHALL include the Command ID

#### Scenario: Recover after a lost response

- **WHEN** the original authorized actor reconciles the command under the same Command ID
- **THEN** the CLI returns the committed Message and endpoint IDs and the current durable notice state from the same authorized snapshot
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
- **AND** after a pending lookup, renewed proof SHALL use only the existing row and SHALL permit at most one resubmission of the same body and ID

#### Scenario: The notice changes after the write returns

- **WHEN** the original authorized actor looks up a recorded Message whose notice has since expired or been suppressed
- **THEN** the result reports the Message as recorded and the present notice state separately
- **AND** the CLI explains that the authorized recipient can use `azami message read` within the body's retention period
- **AND** the CLI explains that the recipient can still read the recorded Message until body retention ends when the notice expires

#### Scenario: Reuse a command with a different intent

- **WHEN** a submission reuses the Command ID with a different body or pinned recipient
- **THEN** the Server refuses without writing
- **AND** a caller outside the original actor scope cannot distinguish a foreign receipt from a missing one

#### Scenario: Lose a submission or lose the response after rollback

- **WHEN** a prepared submission never arrives or rolls back and the Server closes and removes the preparation without a committed receipt
- **THEN** a late submission under the same Command ID cannot write
- **AND** lookup reports an unavailable outcome without claiming that the Message was unsent

#### Scenario: Find no conclusive receipt

- **WHEN** lookup sees an open preparation
- **THEN** it reports a pending outcome and offers only the same lookup

#### Scenario: Look up an unavailable outcome

- **WHEN** lookup finds no visible preparation or committed receipt
- **THEN** it reports the outcome as unavailable, makes clear that a commit remains possible, and ends automatic recovery
- **AND** it tells the caller to confirm with the intended recipient through an existing authorized channel before deciding whether to send again and offers no resend command

#### Scenario: Supply write input with the lookup form

- **WHEN** the caller supplies a destination or body with `--command-id`
- **THEN** the CLI rejects the combination before submitting or consuming the body
- **AND** the diagnostic explains how to send without the flag and how to look up the original Command ID with null-device standard input

### Requirement: Keep preparation capacity available after an attempt ends

The Server SHALL release open preparation capacity atomically when a write
commits or the preparation is closed. Closed preparations SHALL leave no
non-commit history and SHALL NOT block a new preparation.

#### Scenario: Close an attempt while the preparation quota is full

- **WHEN** a full sender or Server preparation quota gains a slot by committing or closing an attempt
- **THEN** a fresh write can prepare immediately if its other prerequisites are met

### Requirement: Read private correspondence and retain bodies for a bounded time

`message read` SHALL page a Member's inbox or fetch one Message for its
original sender or recipient. It SHALL check seat and Node authority and
read the body in one snapshot. Snapshot establishment is the revocation
cutoff for that read. Server-managed bodies SHALL expire after 30 days.
Read help SHALL explain that authorized output can survive in transcripts.

#### Scenario: Continue a page with an explicit size

- **WHEN** a human-readable inbox page has a continuation and the caller specified a page size
- **THEN** the printed continuation preserves that size and the verified Team ID

#### Scenario: Read without native notification

- **WHEN** an authorized recipient reads after a native route is unavailable, expired, or uncertain
- **THEN** the committed Message is available in the inbox
- **AND** native notice and read activity do not produce sender-visible read receipts

#### Scenario: Transfer a Role or close a Team

- **WHEN** a successor, an invalidated seat, an Operator credential, or a Worker credential requests a body through the inbox read
- **THEN** the Server discloses neither the body nor the existence of a Message outside the verified original endpoint

#### Scenario: Lose seat or Node authority during read

- **WHEN** seat or Node invalidation is effective when the read's authorization snapshot is established
- **THEN** neither the inbox page nor the exact read returns a body from the revoked endpoint

#### Scenario: Revoke authority after the read snapshot

- **WHEN** seat or Node invalidation takes effect after an authorized read snapshot is established
- **THEN** the read can complete from that snapshot
- **AND** a subsequent read, including the next page, checks authority anew

#### Scenario: Read an unexpired Message whose body is missing

- **WHEN** the verified endpoint reads an unexpired Message whose body row is missing
- **THEN** the read returns a redacted storage-integrity error without presenting the Message as expired

#### Scenario: Read expired content

- **WHEN** a verified endpoint reads a Message at or after the retention boundary
- **THEN** the read returns its authorized metadata with the body marked unavailable
- **AND** the body is eligible for bounded cleanup without losing the write receipt
- **AND** cleanup uses the expiry on the Message and skips previously swept metadata

#### Scenario: Reuse a cursor outside its inbox

- **WHEN** a page token is used with a different reader or a seat that is no longer authorized
- **THEN** the Server rejects the token or the read without returning another Member's messages or counts

### Requirement: Keep message text private across input and notification

The CLI SHALL read body text from bounded standard input. The Server SHALL
reject recognized credentials at the ledger boundary and use private content
storage. Body text SHALL appear only in authorized read output, with terminal
control sequences rendered safely, or through admitted private native input.
Write output, unadmitted offers, receipt trailers, logs, diagnostics, and
process arguments SHALL omit the body.

#### Scenario: Reject a secret or oversized body

- **WHEN** a submission exceeds the size bound or contains a recognized credential
- **THEN** it records neither a Message nor a notice and the diagnostic omits the supplied text

### Requirement: Carry the Message body in native notices

On every verified native route, the notice SHALL carry the admitted private
body. An unavailable body SHALL leave one scoped `message read` command in its
place. Native input can persist in transcripts.

#### Scenario: Receive a Message

- **WHEN** a notice is admitted while its Message body is available
- **THEN** the recipient's conversation receives the whole body without reading the Server

### Requirement: Send an optional private native notice with verified admission

The Server and Worker SHALL reuse verified native Delivery and Receipt handling
for Message notices. The notice SHALL identify the recorded sender.
Admission SHALL recheck the pinned recipient, placement, authority and Node
generation before disclosing a body.

#### Scenario: Read a notice during a Task

- **WHEN** the Worker renders a pointer notice
- **THEN** it puts the read command on its own line
- **AND** the Agent skills explain when to continue the Task, reply by Message, or report a Task Result

#### Scenario: Lose the native route or change the destination

- **WHEN** the recorded recipient loses the verified native route or their captured placement changes before admission
- **THEN** no notice is submitted to another endpoint and the Message remains recorded
- **AND** while the route is temporarily unavailable before binding, the Server backs off and offers the same Delivery again within its original deadline, even on the same Worker connection. An invalidated pinned endpoint suppresses the notice.

#### Scenario: Show a held notice to its sender

- **WHEN** a Message is recorded and its unadmitted notice is waiting for the pinned endpoint to be observed again
- **THEN** both the write receipt and its read-only Command ID lookup report storage success and the notice status separately for each recipient in text and JSON
- **AND** the receipt distinguishes a known binding mismatch, missing observation, and a pending retry from confirmed handoff, unknown input outcome, and terminal non-delivery
- **AND** the CLI explains the hold and advises checking the recipient through another authorized channel or asking the recipient Team's Operator to inspect its seats
- **AND** status reporting neither changes the pinned endpoint nor schedules a retry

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

### Requirement: Verify the recipient before disclosing a Message body

Admission SHALL recheck the pinned recipient, placement, authority and Node
generation before disclosing a body. Native input can persist in transcripts.

#### Scenario: Lose the native route or change the destination

- **WHEN** the recorded recipient loses the verified native route or their captured placement changes before admission
- **THEN** no notice is submitted to another endpoint and the Message remains recorded
- **AND** while the route is temporarily unavailable before binding, the Server backs off and offers the same Delivery again within its original deadline, even on the same Worker connection. An invalidated pinned endpoint suppresses the notice.

### Requirement: Recover committed notices before their first reservation

The Server SHALL discover committed unreserved Message notices from durable
state on startup and Worker reconnection, independently of Task recovery
and previous scan cursors. All dispatch paths SHALL use the same atomic
first reservation for the original Delivery ID before offering it.
The Server SHALL terminalize unadmitted notices when their deadline expires
or their pinned endpoint is invalidated, including while a Worker is offline.

#### Scenario: Restart after commit and before the first reservation

- **WHEN** the Server restarts after the Message commits but before its notice has a reservation, and the eligible Worker's connection is ready
- **THEN** the Server reserves and offers that same Delivery ID without creating a second Message or requiring another send
- **AND** repeated scans or concurrent dispatch cannot create another first reservation

### Requirement: Bound correspondence and notice load

The Server SHALL independently bound body bytes, accepted sends by sender
and recipient, Server-wide and per-recipient stored body bytes, read-page
size, and pending native notices. The durable quota
SHALL count a write once and be enforced atomically. Native notice capacity
SHALL preserve Message readability and ordinary Task Delivery capacity.

#### Scenario: Race the recipient's quota

- **WHEN** concurrent sends compete for the last allowance of one eligible recipient
- **THEN** at most one write consumes that allowance
- **AND** a throttled caller receives a safe explanation and when to try its unsent write again

#### Scenario: Reach a stored body limit

- **WHEN** adding a new body would exceed either storage budget
- **THEN** the Server rejects the new write without recording its Message or notice
- **AND** existing bodies keep their normal retention and deletion restores capacity

#### Scenario: Fill the native notice backlog

- **WHEN** an eligible write passes the Message limits but its Team and Member already have eight pending notices, or the Server-wide notice backlog is full
- **THEN** the Message is recorded, its body remains readable until its retention period ends, and no notice is queued for that Message
- **AND** the sender sees that the Message was recorded and its notice was skipped because the queue was full
- **AND** ordinary Task Delivery retains its capacity
