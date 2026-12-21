# Direct delivery

## ADDED Requirements

### Requirement: Send and reply without extra effort

A temporarily missing observation SHALL NOT refuse a read, Message, or Report
from a verified sender.

#### Scenario: Send while the Worker refreshes its observations

- **WHEN** a seated agent sends a Message while its window is being observed again
- **THEN** the Server records the Message without asking the agent to retry

### Requirement: Submit a recorded item at once

The Server SHALL push the whole body of a committed Message, Task,
cancellation, or Report to the Worker that holds the recipient's window. The
path SHALL NOT limit the send rate, cap waiting items, or expire an item before
its stored body expires.

#### Scenario: Send to a connected window

- **WHEN** a sender records an item and the recipient's Worker is connected
- **THEN** the recipient's conversation receives the whole body without reading the Server
- **AND** one outcome is recorded after the item itself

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

### Requirement: Tell the sender about non-delivery

An item that was not handed off SHALL stay waiting, and the sender SHALL be
told once with the reason.

#### Scenario: The window cannot receive input

- **WHEN** both routes fail
- **THEN** the sender's conversation receives the reason without asking for it
- **AND** the item is sent again when the recipient's window returns

#### Scenario: The recipient is already unreachable

- **WHEN** a sender records an item for a window that is not connected
- **THEN** the write receipt says that the item is waiting
- **AND** the item is sent when the window returns

#### Scenario: A duplicate observation disappears

- **WHEN** two panes temporarily report the same window ID for a waiting item
- **THEN** the item stays waiting while the window match is ambiguous
- **AND** removing the duplicate wakes the original item when the surviving pane is unchanged
- **AND** the item is offered once to the surviving window without a resend or reconnection
- **AND** reusing the pane address with a different window ID does not wake that item

#### Scenario: A temporary failure ends in the same window

- **WHEN** both routes fail and the window later accepts input without changing
- **THEN** the Worker submits the waiting item without a new observation or reconnection
- **AND** later items for that window were not held back

#### Scenario: The window closes before the turn starts

- **WHEN** an item was handed off to an agent that reports turns, and its window closes first
- **THEN** the item waits and is sent again when the Member's window returns

#### Scenario: Cancel an unsent Task

- **WHEN** a Task is canceled before it is handed off
- **THEN** the Member receives neither the Task nor its cancellation

#### Scenario: The outcome is lost

- **WHEN** the Worker disconnects before reporting an outcome
- **THEN** the Server sends the item again after the Worker returns
- **AND** both inputs carry the same delivery reference
