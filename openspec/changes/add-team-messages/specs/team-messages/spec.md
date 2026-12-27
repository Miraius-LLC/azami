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

- **WHEN** a verified Member runs `member list TEAM` for their own active Team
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

### Requirement: Verify the recipient before disclosing a Message body

Admission SHALL recheck the pinned recipient, placement, authority and Node
generation before disclosing a body. Native input can persist in transcripts.

#### Scenario: Lose the native route or change the destination

- **WHEN** the recorded recipient loses the verified native route or their captured placement changes before admission
- **THEN** no notice is submitted to another endpoint and the Message remains recorded
- **AND** while the route is temporarily unavailable before binding, the Server backs off and offers the same Delivery again within its original deadline, even on the same Worker connection. An invalidated pinned endpoint suppresses the notice.
