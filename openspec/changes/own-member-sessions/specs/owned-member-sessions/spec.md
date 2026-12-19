## Purpose

Let a user complete a Task in a verified foreground conversation that Azami
owns for its entire running lifetime.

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
- **AND** the user exits the launch and seats another launch to change conversations

#### Scenario: Exit while an approval is pending

- **WHEN** the user exits, the terminal disappears or the owner disconnects while waiting for an approval
- **THEN** Azami withdraws authority, discards pending input, cancels the approval and stops and reaps the launch-owned child
- **AND** the pending request cannot supply input or permission to a replacement

### Requirement: Limit the owned conversation to manual Task operations

Azami SHALL expose only Task listing and Result submission as Member
operations through the verified launch's local channel. The Worker SHALL
retain its bearer. The provider SHALL receive neither a Worker nor an
Operator bearer. The existing Member preparation, placement, transaction
and Command ID contracts SHALL apply.

#### Scenario: Complete a Task manually

- **GIVEN** a coordinator has seated the live owned conversation and assigned a Task
- **WHEN** the user directs the Member to list Tasks and explicitly write a Result
- **THEN** the Member uses the authorized seat and the coordinator can read the Result and close the Task

#### Scenario: A tool request exceeds the launch scope

- **WHEN** the conversation requests another Member operation or supplies its own credential, actor or launch identity
- **THEN** Azami refuses before dispatch and grants no other authority

#### Scenario: A submitted Result has an unknown outcome

- **WHEN** Execute may already have been sent before the connection fails
- **THEN** Azami retains the original Command ID for authorized reconciliation and submits no new Result under another ID
