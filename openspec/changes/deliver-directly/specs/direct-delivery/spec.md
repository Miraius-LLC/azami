# Direct delivery

## ADDED Requirements

### Requirement: Submit a recorded item at once

The Server SHALL push the whole body of a committed Message, Task,
cancellation, or Report to the Worker that holds the recipient's window. The
path SHALL NOT limit the send rate, cap waiting items, or expire an item before
its stored body expires.

#### Scenario: Send to a connected window

- **WHEN** a sender records an item and the recipient's Worker is connected
- **THEN** the recipient's conversation receives the whole body without reading the Server
- **AND** one outcome is recorded after the item itself

#### Scenario: An older Worker already received an offer

- **WHEN** the Server has reserved an offer on the previous route
- **THEN** the same delivery stays on that route after the Worker is replaced
- **AND** an offer on the direct route excludes a later reservation on the previous route

#### Scenario: Send while other items are waiting

- **WHEN** another window cannot receive its item
- **THEN** delivery to every other window continues

#### Scenario: Report to a coordinator

- **WHEN** a Member records a Report
- **THEN** the coordinator's conversation receives the whole body without a wait command

### Requirement: Fall back to the window

The Worker SHALL try the agent's native route first. When that route is
missing or refuses the input, the Worker SHALL ask the terminal host to write
the text into the window. The terminal plugin SHALL contain the whole fallback.

#### Scenario: Deliver without a native route

- **WHEN** the agent in the window has no native route and a terminal plugin is available
- **THEN** the plugin writes and submits the body in that window

#### Scenario: Deliver after the conversation changed

- **WHEN** the recipient's window now runs another conversation
- **THEN** that conversation receives the item

#### Scenario: The pane number was reused by another window

- **WHEN** the recipient's window closes and its pane number identifies a different window
- **THEN** the unrelated window receives no input
- **AND** the Message stays waiting and the sender receives one reason
- **AND** a later confirmed placement can redirect the Message to the new window

#### Scenario: A seat moves while input is queued

- **WHEN** the Server commits a move to a different window
- **THEN** it withdraws the pending offer from the original Worker
- **AND** the Worker checks the withdrawal locally before writing input

#### Scenario: An existing seat has no window identity

- **WHEN** a window reports the conversation recorded on the seat
- **THEN** the Server records the window identity and delivers directly without reseating
- **AND** until then the previous route remains available and reports its failure to the sender once

### Requirement: Tell the sender about non-delivery

An item that was not handed off SHALL stay waiting, and the sender SHALL be
told once with the reason.

#### Scenario: The window cannot receive input

- **WHEN** both routes fail
- **THEN** the sender's conversation receives the reason without asking for it
- **AND** the item is sent again when the recipient's window returns

#### Scenario: The outcome is lost

- **WHEN** the Worker disconnects before reporting an outcome
- **THEN** the Server sends the item again after the Worker returns
- **AND** both inputs use the same delivery ID
- **AND** retries on the same Codex thread use the same client message ID

#### Scenario: Handoff and turn start are separate evidence

- **WHEN** the native route accepts input
- **THEN** the Message is marked handed off to the window
- **AND** the status is marked started only after a matching prompt hook
- **AND** the hook can resolve a recorded offer after the Worker reconnects

### Requirement: Reach a window while it works

A Message for a working agent SHALL reach its current turn when the agent
supports that. It SHALL NOT interrupt running tools. A Task SHALL wait for the
current turn to end.

#### Scenario: Answer a working Member

- **WHEN** a coordinator answers a Codex Member whose turn is running
- **THEN** the Member reads the whole answer at the next step of that turn, once

#### Scenario: The turn ends first

- **WHEN** Codex refuses the Message because the turn has ended
- **THEN** the Message enters the queue once

#### Scenario: The turn is interrupted

- **WHEN** Codex accepted the Message but the turn stopped before reading it
- **THEN** the Message is submitted again after the conversation becomes idle
