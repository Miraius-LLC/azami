## Purpose

Let a user complete a Task in a verified foreground conversation that Azami
owns for its entire running lifetime. These requirements apply to the owned
launcher. The default interactive Codex launcher on macOS and Linux uses the
standard Codex interface and seated CLI instead.

## ADDED Requirements

### Requirement: Own one conversation in a foreground pane

Azami SHALL own one provider child and one conversation per foreground
client. The client SHALL use Codex App Server stdio or Antigravity ACP v1
stdio and take the exact conversation ID from the child connection. The
Herdr pane SHALL provide the terminal for user interaction.

#### Scenario: Seat a conversation before its first prompt

- **WHEN** the owner starts a conversation and the Worker verifies the live owner, its conversation and its pane
- **THEN** the picker can select that seat using the current Worker observation and Server revision
- **AND** startup and seating require zero prompts or turns

#### Scenario: Startup does not establish ownership

- **WHEN** the provider exits, times out, or fails to establish the conversation or local channel
- **THEN** the pane is ineligible for Member seating and Azami cleans up the children and resources of that launch

#### Scenario: Use and leave an owned conversation

- **WHEN** the user enters prompts in a ready pane
- **THEN** the pane displays responses and supports explicit approval, denial, interruption and exit
- **AND** exiting and reopening creates a fresh launch eligible for the existing verified same-window rebind

#### Scenario: Exit while an approval is pending

- **WHEN** the user exits, the terminal disappears or the owner process exits while waiting for an approval
- **THEN** Azami withdraws authority, discards pending input, cancels the approval and stops and reaps the launch-owned child
- **AND** the pending request cannot supply input or permission to a replacement

### Requirement: Limit the owned conversation to manual Task operations

Azami SHALL expose only Task list and Result write for one Server,
Team, Member and placement fixed by existing authorized seat selection.
It SHALL return assigned Tasks only and recheck assignment and
placement in the Result transaction. The launch reference SHALL be
private, revocable and omitted from logs and history. The provider
SHALL receive no Worker or Operator bearer.

#### Scenario: Complete a Task manually

- **GIVEN** a coordinator has seated the live owned conversation and assigned a Task
- **WHEN** the user directs the Member to list Tasks and explicitly write a Result
- **THEN** the Member uses the authorized seat and the coordinator can read the Result and close the Task from a separate supported seat

#### Scenario: A tool request exceeds the launch scope

- **WHEN** a pane has multiple seats and no authorized selection, or the conversation requests outside its fixed scope or submits a Result for a reassigned Task
- **THEN** Azami refuses at selection, dispatch or transactional authorization as applicable and exposes no unrelated Task or Result effect
- **AND** the launch tools confer no authority on a general CLI invocation

#### Scenario: A submitted Result has an unknown outcome

- **WHEN** Execute may already have been sent before the connection fails
- **THEN** Azami retains the original Command ID for authorized reconciliation and submits no new Result under another ID

### Requirement: Authorize the existing Message CLI from an owned Codex conversation

The existing Member Message CLI SHALL be available to a verified live
owned Codex caller in an ordinary terminal or a Herdr window. It SHALL
use the current seat, launch and Worker generation for Prepare and the
existing authorization at Execute. The MCP tool list is unchanged.

#### Scenario: Reply from an owned Codex conversation in Herdr

- **WHEN** a subprocess of the verified provider invokes the existing Member Message CLI after the launch has a current placement
- **THEN** the Worker SHALL verify the caller's ancestry and current foreground owner before resolving the seat
- **AND** the Server SHALL use the current owned observation and placement to authorize the Message as the seated Member
- **AND** a stale launch, a previous placement or a process outside the verified owner chain SHALL confer no Member write authority

#### Scenario: An owned Message races with withdrawal

- **WHEN** an owned Member Message reaches its final authorization check
- **THEN** the Server SHALL acquire the Node gate after the Ledger writer and recheck generation and revision while holding the gate through COMMIT
- **AND** withdrawal ordered first SHALL leave no Message body, Event or Delivery row
- **AND** commit ordered first SHALL record at most one effect under the original Command ID
