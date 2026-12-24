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

`azami member move MEMBER --fresh` SHALL require a verified coordinator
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
only while coordinator, Worker and old placement are current and the
ordinary provider verifies the replacement binding. The successor SHALL
receive a new Member ID in the same Role.

#### Scenario: Reuse the terminal with a fresh session

- **WHEN** the old child has exited and a verified coordinator explicitly requests fresh restart
- **THEN** the parent starts a new Claude Code conversation in the same terminal and working directory
- **AND** the selected ID and startup hook agree before the first turn
- **AND** the Server seats the successor without erasing saved history or moving old Tasks

#### Scenario: Restart in an ordinary Unix terminal

- **GIVEN** a seated Claude Code session was launched with `azami agent create claude` in an ordinary macOS or Linux terminal
- **WHEN** the child exits and the coordinator requests `azami member move MEMBER --fresh`
- **THEN** the same local relay verifies the new child's foreground terminal and registered conversation
- **AND** the verified successor takes the same Role in the same terminal and can receive new Tasks and Messages
- **AND** a session started directly with `claude` does not acquire restart authority

#### Scenario: Proof is absent or a seat changes

- **WHEN** startup proof or ordinary observation is missing, stale or mismatched, or authority or placement changes before the transfer
- **THEN** the replacement does not receive the Role or Delivery
- **AND** the result distinguishes an unseated launch from a launch that never happened

### Requirement: Use ordinary authority after fresh restart

The replacement SHALL use the existing Worker observation, Member
Prepare and Execute, native Delivery and Receipt paths. The Transfer
SHALL irreversibly retire the old placement. A returning native UUID
SHALL NOT restore its Member proof, allow fresh Prepare for that old
seat, or re-enable its Delivery. A host without equivalent current
provider observations SHALL support launch only.

#### Scenario: The old UUID returns after replacement

- **WHEN** the new Member is seated and Claude Code manually resumes the old UUID
- **THEN** an old prepared operation and a fresh Prepare cannot use the retired placement
- **AND** the old Delivery cannot be admitted or redirected to the replacement
- **AND** ordinary binding mismatch and missing observation behavior applies

#### Scenario: The parent starts without a current provider observation

- **WHEN** the local launcher can verify a child but its terminal host has no ordinary current Worker binding
- **THEN** the replacement remains unseated and receives no Delivery

### Requirement: Preserve ordinary inputs during a live session change

Claude Code 2.1.348 SHALL use only the existing observation and input
path. The dedicated managed authority that would order a live clear
or resume strictly against enqueue and Member Execute SHALL remain
disabled. The person's ordinary interactive controls SHALL remain
available.

#### Scenario: Live clear or resume on the ordinary path

- **WHEN** a person uses clear or resume on Claude Code 2.1.348
- **THEN** the dedicated managed input and Execute path stays disabled
- **AND** the user can complete the manual operation and ordinary Worker observations govern subsequent access

### Requirement: Preserve outcomes across replacement and retry

Each restart SHALL address one original placement, parent and exited
launch, with at most one active reservation, hold and spawn for that tuple
across all Command IDs. An uncertain report SHALL be reconciled without a
new launch or a new input submission. A disconnect or deadline alone SHALL
NOT prove non-submission or non-commit. An old Delivery and its Receipts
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

- **WHEN** callers race to restart the same old placement, parent and exited launch with distinct Command IDs
- **THEN** only one reservation, hold, spawn and Role transfer can succeed
- **AND** the loser leaves no independent reservation or hold
- **AND** the CLI shows the sent Command ID and an inspection command even if reservation is unconfirmed

#### Scenario: Inspect a restart with an uncertain result

- **WHEN** the current coordinator of the original Team supplies the Team, Member and Command ID, including after a coordinator change
- **THEN** the lookup discloses only the original operation's outcome and sends no restart or Delivery
- **AND** a former coordinator who lost authority and a coordinator from another Team cannot inspect it

#### Scenario: First delivery after transfer

- **WHEN** the verified replacement receives its first new Task and its native route is ready
- **THEN** the Worker submits one input to the replacement and records its own Receipt
- **AND** old input and late Receipts cannot affect the replacement's Delivery
