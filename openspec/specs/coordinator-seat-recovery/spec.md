# coordinator-seat-recovery Specification

## Purpose

Recover a seated Member or coordinator after the previous Claude conversation
ends, or restore the coordinator's seat when the same live conversation moves
to a new address. Both use evidence from the current enrolled Worker.

## Requirements

### Requirement: Verify a replacement Claude conversation in the same live pane

On macOS and Linux, reconnect SHALL authenticate the local CLI peer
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

Reconnect SHALL use the current authenticated Worker's retained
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

#### Scenario: The caller already holds its seat

- **WHEN** the caller's pane and conversation already hold the only seat the named Member has at that pane, and current Worker evidence confirms them
- **THEN** the command succeeds, whether the caller is the coordinator or another Member, and the Server records no Ledger event
- **AND** it corrects a stale recorded window unless that window is still present at another pane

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

### Requirement: Restore the coordinator at a new address for the same conversation

When an enrolled coordinator uses `member move` to restore the same session ID
at a different pane on the same Node, a current observation SHALL report the
session only at the destination pane. The prior pane ID and recorded window ID
SHALL be absent. The Server SHALL verify the existing coordinator authority and destination revision.

#### Scenario: The same conversation appears at only the new address

- **WHEN** the current enrolled Worker reports the coordinator's existing session only at the new pane, and neither the old pane nor its recorded window is present
- **THEN** the coordinator can restore the seat at the new address with `azami member move MEMBER --team TEAM-ID`

#### Scenario: The previous address or session location is unresolved

- **WHEN** the observations are stale, the previous address is still present, or the session appears at another pane
- **THEN** the same-session move is refused and the old placement remains recorded
- **AND** moving to a different conversation still requires the enrolled recovery checks, including that the old session is no longer observed on an active source Node

#### Scenario: The coordinator already occupies the caller's window

- **WHEN** the seat already followed the same conversation to the caller's pane and the current enrolled Worker confirms it there
- **THEN** the command reports the current seat as restored and the Server records no Ledger event
- **AND** it corrects a stale recorded window unless that window is still present at another pane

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

- **WHEN** the launch was never observed, was evicted, or was lost when the Worker process was replaced
- **THEN** report the missing history and direct a Member to the current coordinator and a coordinator to restore the seat from a new enrolled window

#### Scenario: The replacement is on a different pane or Herdr instance

- **WHEN** the pane, Node, OS user or live Herdr peer differs, including after restart or live handoff
- **THEN** identify the failed continuity check and direct the caller to authorized manual recovery
- **AND** for a coordinator moving to a different pane or Node, point to existing seat setup because owner rebind requires the same Node and target

#### Scenario: The provider is outside reconnect scope

- **WHEN** the caller uses Codex or another unsupported provider
- **THEN** report the unsupported provider and point to the existing recovery workflow for that seat

#### Scenario: There is more than one eligible Team

- **WHEN** more than one Team has a qualifying placement
- **THEN** suggest `--team TEAM-ID` and show only qualifying Team IDs

#### Scenario: Team selection yields no unique placement

- **WHEN** the selected Team has no eligible placement or still has more than one
- **THEN** report the selection outcome and direct the caller to correct the Team or restore the seat through the current coordinator or a new enrolled coordinator window
- **AND** do not select a Member automatically

### Requirement: Reconcile the original reconnect command without writing

The CLI SHALL generate the Command ID before sending the local
request. It SHALL send that ID with the request and report it for
an uncertain result. Lookup SHALL authorize the current recorded
successor against the reconnect intent, current placement Event and
destination, even after the original Worker connection or launch
history is gone. Lookup SHALL write no placement or Delivery.

#### Scenario: The Worker-to-CLI response is lost after commit

- **WHEN** the write commits but the CLI receives no confirmed result
- **THEN** the CLI reports the original ID and shows `azami member move MEMBER` with the original Command ID
- **AND** lookup by the current successor reports the recorded outcome, or that the outcome cannot be confirmed if no result is available

#### Scenario: Another caller or intent uses the same Command ID

- **WHEN** the caller is not the current recorded successor or the ID refers to a different intent
- **THEN** lookup reveals no outcome

#### Scenario: A managed Worker returns a delayed reply

- **WHEN** the host has stopped waiting for a write and a lookup with the same Command ID is waiting
- **THEN** the delayed write reply cannot complete the lookup, which receives only the reply for its own generation and attempt

#### Scenario: The local listener closes without a reply

- **WHEN** the CLI sends the request but the local listener closes without replying
- **THEN** the CLI keeps the result uncertain and advises updating the Worker and restarting its managed service before looking up the original Command ID

#### Scenario: Reconnect confirms a seat

- **WHEN** reconnect confirms the restored Team and Member
- **THEN** the CLI shows `azami task list --team TEAM-ID` for reading the open Tasks in that Team

### Requirement: Continue eligible Task delivery after a coordinator move across Nodes

When an authorized coordinator move to a verified window on another Node
continues an existing Task Delivery, the Server SHALL register the
successor for the destination Node in the same transaction as the move.
The original attempt SHALL retain its recorded destination.

#### Scenario: Input admission has not started

- **GIVEN** a Task has an outstanding fenced offer whose input admission has not started
- **WHEN** the coordinator moves to a verified window on a different Node
- **THEN** the new Node can discover exactly one successor for the same Task using normal Delivery recovery

#### Scenario: A Task was already handed off or cancelled

- **WHEN** the coordinator moves to a verified window on a different Node after the Task was handed off or cancelled
- **THEN** the move creates no successor for that Task
