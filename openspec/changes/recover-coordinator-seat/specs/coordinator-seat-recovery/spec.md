## ADDED Requirements

### Requirement: Reconnect the verified conversation on the enrolled Node

The enrolled Worker SHALL verify one foreground launch with the same
conversation UUID on its own Node and OS user, and current observations
SHALL establish the old window is absent. The Server SHALL enforce that
both placements belong to the enrolled Node. Automatic and explicit
reconnect SHALL share the rebind writer, including for coordinators,
without an Operator credential.

#### Scenario: The terminal host recreates an idle coordinator window

- **WHEN** an accepted observation update establishes the same conversation UUID in one verified foreground launch on the same enrolled Node and OS user, and complete current observations show the old window has gone
- **THEN** recovery from that update retains the same Team, Member and Role at the new window without a command from the window
- **AND** an eligible waiting Message can reach the restored coordinator once without a resend
- **AND** an ordinary Member's seat can recover in the same way

#### Scenario: Two sources observe the same foreground launch

- **WHEN** native and plugin observations agree on the PID, process start identity and UUID
- **THEN** they count as one launch and the eligible observation transition triggers the writer once
- **AND** repeated observations without a change do not trigger it again
- **AND** two distinct live launches or missing proof leave the seat to the existing recovery workflow

#### Scenario: The old binding has no recorded UID or store

- **WHEN** the Worker verifies that the live foreground uses the recorded UUID in the canonical store of its enrolled OS account, and the existing provider binding for that UUID exactly matches the recorded same-Node source
- **THEN** absent UID and store fields in the old binding do not prevent reconnect
- **AND** an alternate store without prior matching evidence, an ambiguous runtime registration, or a changed UUID cannot qualify under this rule

#### Scenario: Only the window address changes

- **WHEN** a verified conversation keeps its current foreground process and its window ID changes, including after a provider socket relocation
- **THEN** the writer checks the committed source placement and recorded window, advances one placement Event with the new window and verified revision, and stores the new window through replay even if the pane and conversation binding are unchanged
- **AND** it requires no prior process exit or saved window alias

#### Scenario: The common recovery evidence is insufficient

- **WHEN** the old window is still present or its absence is unverified, the exact UUID, Node or OS user cannot be matched, a different live attachment also claims the conversation, or the observation is stale or contradictory
- **THEN** neither recovery route changes the placement or discloses private Messages or other Members' placements
- **AND** a pane label, pane ID or caller-supplied session ID alone cannot authorize a move, and a detached child cannot stand for the verified foreground

#### Scenario: A caller requests explicit reconnect

- **WHEN** a CLI caller requests explicit reconnect
- **THEN** the Worker verifies the local peer's kernel identity and confirms that the verified foreground process and start identity appear in the caller's ancestry before it may submit the claim
- **AND** an unverified caller cannot transfer the seat

#### Scenario: A provider restart opens a new conversation in the same pane

- **WHEN** a verified local caller requests reconnect from the current Claude foreground in the same pane on the same enrolled Node and OS account, and complete observations show that the old window is absent
- **THEN** the existing writer may move its seat to the new conversation even if its UUID differs
- **AND** a caller from a different pane cannot use this recovery path
- **AND** a new Team requested through the registered Node can use the verified source pane without moving the old seat

#### Scenario: The claimed placement changes before commit

- **WHEN** the Worker generation, source placement or exact destination observation changes, the Team closes, or another Member occupies the destination before commit
- **THEN** the shared writer refuses the move and leaves the original state intact
- **AND** after a successful commit an old Prepare is refused, and a returning old window cannot obtain a fresh Prepare or input admission even when the pane and session are unchanged

#### Scenario: The address-only reconnect reply is lost

- **WHEN** the confirmed successor inspects the original Command ID
- **THEN** lookup verifies the recorded reconnect intent, successor placement Event and window against the currently verified caller and its current revision
- **AND** a revision renewed after restart can verify the same stored window, and lookup writes no placement or Delivery

#### Scenario: An older peer cannot verify the lineage case

- **WHEN** either peer lacks support for the lineage-based reconnect intent
- **THEN** the existing unsupported diagnostic is returned and the seat is unchanged
- **AND** the earlier same-pane fresh-launch workflow retains its original requirements

### Requirement: Show self-reconnect guidance on an ordinary operation

When normal Member entry denies a request because the current window
has no seat, the CLI SHALL explain a verified recoverable placement and
give the reconnect command as a next action in English, Japanese and
JSON `next_commands`. Candidate checks SHALL be read-only and limited
to a kernel-verified local caller whose ancestry contains the verified
foreground process and its start identity.

#### Scenario: A coordinator tries to list Tasks after their window changes

- **WHEN** the ordinary Task list cannot enter the seat and the Worker confirms one eligible stale placement for that caller and Team
- **THEN** the response explains that the seat refers to the old window and suggests `azami member reconnect --team TEAM-ID`
- **AND** running that command once restores access to the original Task list and wakes eligible waiting Messages
- **AND** the refusal and its guidance alone neither move the seat nor replay the command

#### Scenario: The ordinary caller cannot be verified for recovery

- **WHEN** the caller or continuity cannot be verified, the requested Team is unrelated, or the peer does not support recovery
- **THEN** the ordinary denial remains and reveals no recoverable placement or other Team

#### Scenario: The observation is temporarily unavailable

- **WHEN** a normal Member operation fails because observation is missing or refreshing and an old-window mismatch cannot be established
- **THEN** the response keeps the existing observation refresh guidance
- **AND** it does not suggest that the old seat has been lost

### Requirement: Resume an unattempted Message after lineage reconnect

The placement commit SHALL fence the earlier placement and order the
old direct claim in the same writer. Recovery SHALL preserve the Message
ID, endpoints, body and deadline. A legacy notice SHALL keep its queue
slot and advance only when the old attempt is durably unadmitted and
eligible. Existing delivery wakeups SHALL dispatch eligible items.

#### Scenario: The seat commits before the old direct claim

- **WHEN** the placement commit wins before an old direct claim and the retained, unexpired Message can be delivered to the restored window
- **THEN** the old claim fails and the Message is offered once to the restored window with the original Delivery ID, without a resend
- **AND** reconnect replay and repeated dispatch do not create another input

#### Scenario: The old direct claim commits first

- **WHEN** a claim for the old placement commits before reconnect and no outcome establishes non-submission
- **THEN** reconnect sends zero copies of the body to the new window, even if the old offer is delayed or no input has been reported
- **AND** a late Receipt stays with the original attempt and lookup by the original reconnect Command ID does not send another offer

#### Scenario: Input may already have reached the previous window

- **WHEN** input was admitted or its result is uncertain, the Message expired, or its body is unavailable
- **THEN** reconnect does not submit that input again
- **AND** any retained Message stays readable to the recovered Member through the normal read path

## MODIFIED Requirements

### Requirement: Verify a replacement Claude conversation in the same live pane

For fresh-launch recovery in the same live pane on macOS and Linux,
reconnect SHALL authenticate the local CLI peer
and verify its ancestry against the current foreground Claude. Each
canonical pane and foreground response SHALL carry the Herdr peer UID,
PID and start identity from the connection that supplied it. Reads in
the same check SHALL agree on the peer generation. The Worker SHALL
retain that original stamp with each old launch observation.

#### Scenario: Herdr is replaced between foreground reads

- **WHEN** a second read comes from a different Herdr peer generation, even if it returns the same canonical pane ID
- **THEN** reconnect refuses the claim and keeps the earlier observation's original stamp

#### Scenario: A caller has no session marker

- **WHEN** the CLI peer lacks a session marker but its ancestry matches the verified foreground Claude and exactly one current registration identifies that Claude's binding
- **THEN** the missing marker does not prevent recovery
- **AND** a marker, if present, must agree with the registration

#### Scenario: Claude switches conversation before the claim is sent

- **WHEN** the Worker rechecks the Herdr peer and pane, Claude process generation and binding immediately before sending and any of them has changed
- **THEN** it refuses the claim, including a binding switch within an unchanged Claude process

### Requirement: Recover one stale placement from the current Worker's launch history

Fresh-launch recovery in the same live pane SHALL use the current
authenticated Worker's retained
observations for the same enrolled Node, OS user, Herdr generation,
canonical pane and old binding. It SHALL require at least one match
and positive exit evidence for every matching launch. The Server SHALL check the Ledger
source placement and current destination revision. A dedicated
reconnect authorization SHALL limit the shared writer to one seat on
the same Node and canonical pane.

#### Scenario: A fresh Claude follows a normal exit in the same pane

- **WHEN** a plain new Claude requests reconnect with a verified different binding, and all recorded generations matching the old binding have positively ended
- **THEN** the Server transfers the single eligible placement in one write, preserving its Team, Member and Role, whether the caller replaces a coordinator or another Member
- **AND** the new placement can use its Tasks, Reports and retained Messages without an Operator token

#### Scenario: Claude crashes without a session hook

- **WHEN** the previous Claude crashes without a SessionEnd hook but its exit and the other reconnect conditions are verified
- **THEN** the replacement can reconnect

#### Scenario: The Worker reopens its Server connection

- **WHEN** the same Worker process retains the qualifying history and reports the verified destination on its new authenticated connection
- **THEN** recovery can use that history without a Server observation of the old binding on either connection

#### Scenario: An older live launch was evicted

- **WHEN** eviction removes a launch without positive exit evidence while a later matching launch that ended remains recorded
- **THEN** the Worker treats its reconnect history as incomplete and refuses the move as unknown, directing the caller to authorized manual recovery

#### Scenario: The evidence changes during the write

- **WHEN** the enrollment, current Worker connection generation, source placement Event or destination revision changes before commit
- **THEN** the shared writer refuses the stale request
- **AND** requests against the same old placement cannot both advance it

#### Scenario: Pending or earlier input exists

- **WHEN** the dedicated reconnect entry advances the placement
- **THEN** it fences old Member proofs and new input admission on the old placement and applies the existing same-pane notice handoff for pending, unexpired, unadmitted notices with retained bodies
- **AND** a Task with earlier admission qualifies only with definitive non-submission for that admission
- **AND** possible or sent input is never replayed, and late Receipts stay with the original Delivery

### Requirement: Give the caller a specific next action

Reconnect refusals SHALL change no placement. The CLI SHALL return
a typed reason, retry guidance and the corresponding next action.

#### Scenario: The destination revision is not ready

- **WHEN** the new binding is still being verified or its revision is not yet current on the Server
- **THEN** explain the missing observation and suggest retrying reconnect once the new binding is verified and current

#### Scenario: At least one matching old launch is alive

- **WHEN** any recorded launch matching the old binding is still alive, even if a newer matching launch has exited
- **THEN** tell the caller to exit the old Claude before retrying

#### Scenario: The old process state is unknown

- **WHEN** a process lookup fails, is ambiguous, or otherwise cannot distinguish exit from a live process
- **THEN** report that exit could not be verified and direct the caller to authorized manual recovery if the OS evidence cannot be restored

#### Scenario: The old observation is missing

- **WHEN** the launch history is unavailable and the Worker cannot prove the same conversation or a verified resume from the recorded binding
- **THEN** report the missing evidence and point to the existing authorized recovery workflow

#### Scenario: The replacement is on a different pane or Herdr instance

- **WHEN** the enrolled Node or OS user differs, or the pane or Herdr instance changes without verified conversation continuity
- **THEN** identify the failed continuity check and point to the existing authorized recovery workflow

#### Scenario: The provider is outside reconnect scope

- **WHEN** the caller uses Codex or another unsupported provider
- **THEN** report the unsupported provider and point to the existing recovery workflow for that seat

#### Scenario: There is more than one eligible Team

- **WHEN** more than one Team has a qualifying placement
- **THEN** suggest `--team TEAM-ID` and show only qualifying Team IDs

#### Scenario: Team selection yields no unique placement

- **WHEN** the selected Team has no eligible placement or still has more than one
- **THEN** report the selection outcome and direct the caller to correct the Team or ask the current coordinator or owning Operator for recovery
- **AND** do not select a Member automatically
