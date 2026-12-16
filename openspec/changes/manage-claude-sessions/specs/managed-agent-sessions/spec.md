## Purpose

Define the lifecycle of an Azami-managed interactive agent and how a
coordinator explicitly seats a fresh session after the previous child exits.

## ADDED Requirements

### Requirement: Own an opted-in interactive Claude Code process

Azami SHALL run interactive Claude Code under a local parent that owns
the child, observes its exit, and can launch in the same terminal without
writing terminal input. The person SHALL retain direct access to the
stock TUI. A supported terminal host SHALL supply presentation and launch
placement independently of the parent contract.

#### Scenario: Start through a terminal adapter

- **WHEN** the person opts into a managed Claude Code pane through Herdr
- **THEN** Herdr launches the same parent that can be invoked without Herdr
- **AND** the pane can display the child without providing seat authority

#### Scenario: Exit Claude Code locally

- **WHEN** the person exits Claude Code in its TUI
- **THEN** the parent observes that child's exit and remains available in the same terminal
- **AND** no successor starts automatically

### Requirement: Require explicit after-exit restart authority

`azami member restart MEMBER --fresh` SHALL require a verified coordinator
of an active Team and an explicit different Member in that Team. It SHALL
target the managed parent and placement currently recorded for the Member.
The command SHALL refuse a live or unverified child and SHALL NOT signal
it or send terminal input. The target SHALL have no open Tasks or unresolved
Delivery input.

#### Scenario: A live child has work or an unsent draft

- **WHEN** a coordinator requests restart while the child is still alive
- **THEN** Azami leaves the child and seat alone and asks the person to save or finish work and exit Claude Code in its terminal

#### Scenario: A caller or target is outside the authorized scope

- **WHEN** the caller is an ordinary Member or Operator, has lost the coordinator seat, or selects a target outside the selected active Team
- **THEN** the command refuses without starting a child or disclosing the target's state

#### Scenario: Work or input is unsettled

- **WHEN** the target has an open Task or input may still have reached its old session
- **THEN** the command refuses and identifies the existing work or input inspection path

### Requirement: Verify and seat the replacement launch

The replacement SHALL start with a new native session ID. Startup proof
SHALL match the selected ID, live parent and current child launch, using
Claude Code's startup hook. The Server SHALL commit one Role transfer
only while the coordinator, Worker and expected placement are current.
The successor SHALL receive a new Member identity in the same Role.

#### Scenario: Reuse the terminal with a fresh session

- **WHEN** the old child has exited and a verified coordinator explicitly requests fresh restart
- **THEN** the parent starts a new Claude Code conversation in the same terminal and working directory
- **AND** the selected ID and startup hook agree before the first turn
- **AND** the Server seats the successor without erasing saved history or moving old Tasks

#### Scenario: Proof is absent or a seat changes

- **WHEN** startup proof is missing, stale, or mismatched, or authority or placement changes before the transfer
- **THEN** the replacement does not receive the Role or Delivery
- **AND** the result distinguishes an unseated launch from a launch that never happened

### Requirement: Retire capabilities with the launch

The Worker SHALL verify a current launch for Member authority and native
input. Exit, parent loss, an in-process session change, or lost observation
continuity SHALL prevent stale seat authority and Delivery. An old session
ID returning SHALL NOT revive its placement. A managed target SHALL NOT
fall back to a terminal adapter for input.

#### Scenario: Manual switch wins before an admitted operation

- **WHEN** Claude Code clears or resumes before native enqueue or after an old Member Prepare but before Execute commits
- **THEN** no input enters the new session under the old binding and no Member write commits under the old placement
- **AND** a missing, delayed or timed-out hook, or a return to the old UUID, cannot make an old operation eligible

#### Scenario: A provider cannot enforce current-session admission

- **WHEN** the provider build cannot enforce the required ordering with native input and Member Execute
- **THEN** managed seat authority and Delivery remain disabled for that build
- **AND** the person's normal interactive clear and resume remain available

#### Scenario: The human clears or resumes inside the live child

- **WHEN** Claude Code changes its session in the same process or the live session cannot be confirmed
- **THEN** Azami withholds Member authority and new native input for the old placement
- **AND** a delayed hook or a return to the old native ID cannot reactivate it

#### Scenario: A parent goes away while its child might still exist

- **WHEN** the parent connection disappears and the child may still be running
- **THEN** Azami withholds restart, seating and Delivery to that launch
- **AND** it shows that the person must inspect the terminal locally

### Requirement: Preserve outcomes across replacement and retry

Each restart SHALL address one original placement and launch at most one
replacement for it. An uncertain report SHALL be reconciled without a
new launch or a new input submission. An old Delivery and its Receipts
SHALL remain associated with their original placement.

#### Scenario: A reservation closes before a start claim

- **WHEN** coordinator or placement changes, the Team ends, the Node is revoked, or the parent is lost before the start claim
- **THEN** the Server closes the original reservation and a delayed claim cannot start Claude
- **AND** Task and Delivery admission follow the resulting placement under the same writer order

#### Scenario: A reservation is invalidated after a start claim

- **WHEN** a claimed restart loses authority or continuity before seating
- **THEN** an existing replacement is unseated and the operation cannot be replayed
- **AND** the current coordinator can inspect the result by Command ID and retire an unresolved placement through the existing seating rules

#### Scenario: A restart reply is lost or duplicate requests arrive

- **WHEN** callers repeat the same restart or race to restart the same old placement
- **THEN** the existing result or last verified phase is returned to an authorized caller
- **AND** there is at most one replacement child and one Role transfer

#### Scenario: Inspect a restart with an uncertain result

- **WHEN** the original authorized coordinator supplies the original Team, Member and Command ID for inspection
- **THEN** the lookup sends no restart or Delivery and discloses only the original operation's outcome

#### Scenario: First delivery after transfer

- **WHEN** the verified replacement receives its first new Task and its native route is ready
- **THEN** the Worker submits one input to the replacement and records its own Receipt
- **AND** old input and late Receipts cannot affect the replacement's Delivery
