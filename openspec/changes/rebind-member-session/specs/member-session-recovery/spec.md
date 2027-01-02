## Purpose

Preserve an existing Team seat and its work when the continuation of a
Member's conversation can be verified.

## ADDED Requirements

### Requirement: Keep the recorded seat across agent exit

Azami SHALL retain a Member's placement and work when its agent exits or
becomes unavailable. The seating writer SHALL compare current Worker
evidence and the existing placement before attaching a verified
continuation. An explicit replacement SHALL use existing seating authority.

#### Scenario: The same conversation reopens

- **WHEN** current Worker evidence confirms a reopened conversation continues the recorded seat
- **THEN** the same Member, Role, Tasks, and authorized history remain available at the confirmed placement

#### Scenario: A new agent opens where the earlier agent ended

- **WHEN** the Worker confirms that a Member's agent ended and that one new conversation of any agent kind runs in the foreground of the same terminal
- **AND** neither that window nor the new conversation holds another seat
- **THEN** the Member's seat and open work follow the new conversation
- **AND** input that the earlier conversation may have received is not sent again

#### Scenario: The terminal host still lists the ended agent

- **WHEN** the Worker confirms that a Member's agent ended and a new agent opens in its terminal
- **AND** the terminal host still lists the ended agent in that same window without a verified foreground
- **THEN** the listing does not keep the seat from following the new conversation

#### Scenario: The earlier conversation returns after a new agent took the seat

- **WHEN** the earlier conversation reopens in another window
- **THEN** the seat stays with the new conversation

#### Scenario: The earlier conversation returns in the window it left

- **WHEN** the agent that took the seat ends and the earlier conversation reopens in that same window
- **THEN** the seat follows it there, wherever that conversation was seen before

#### Scenario: Several ended conversations left seats in one window

- **WHEN** a new agent opens in a window where more than one ended conversation still holds a seat
- **THEN** every seat stays recorded for its own conversation
- **AND** each coordinator with waiting work is told

#### Scenario: An agent ends with a Message it may have received

- **WHEN** a Member's seat follows a new agent and the earlier agent, which has ended, may have received a Message
- **THEN** the sender is told that the delivery is unconfirmed, whatever kinds of agent are involved

#### Scenario: The coordinator reserved a restart of the Member

- **WHEN** a new agent opens in the Member's window while a coordinator's restart of that Member is pending
- **THEN** the seat waits for the restart to settle

#### Scenario: The earlier agent may still be running

- **WHEN** an agent starts from inside the seated agent, or the Worker cannot confirm that the seated agent ended
- **THEN** the seat stays recorded for the earlier conversation

#### Scenario: A terminal closes while the Worker is stopped

- **WHEN** a seated conversation reopens in another ordinary terminal on macOS or Linux while the Worker is stopped, and the starting Worker proves that the recorded terminal ended
- **THEN** the seat and its waiting work follow the conversation
- **AND** a recorded terminal that cannot be checked never moves the seat

#### Scenario: There is insufficient continuity evidence

- **WHEN** a window is reused or a successor cannot be verified
- **THEN** the seat and pending work stay recorded
- **AND** the observation grants no authority or input to the unverified conversation

### Requirement: Keep work in its original delivery history

Azami SHALL reuse the original work and delivery history when a seat
continues. It SHALL allow input to follow only after the original attempt is
known to be unsubmitted. Accepted input, unresolved input, and late Receipts
SHALL remain associated with the original attempt.

#### Scenario: The placement changes while input is unresolved

- **WHEN** an authorized seat change commits while an earlier input attempt remains unresolved
- **THEN** the replacement receives no repeated input
- **AND** later evidence is reconciled with the original attempt and its recorded destination

#### Scenario: A seat moves while a Message is offered

- **WHEN** a waiting Message was offered to the earlier placement and becomes eligible at the new one
- **THEN** the Server withdraws the earlier offer before it offers or holds the Message for the new placement

#### Scenario: Input is confirmed unsubmitted after the placement changed

- **WHEN** the Worker reports definitive non-submission for an admitted Task input after the Member's placement changed
- **THEN** the Server registers one linked attempt at the Member's current placement in the same transaction and checks that placement without waiting for the next scan
- **AND** a repeated report, a later placement change, or a return to the original conversation keeps the Task on that single chain of attempts
- **AND** no attempt is added when the Task is closed, canceled, reassigned, or already reported, the seat is gone, or the input was accepted or its outcome is unknown

### Requirement: Preserve managed Claude Code seats during a restart

The seating writer SHALL preserve the recorded seat when work remains
unresolved or when the managed restart cannot be confirmed.

#### Scenario: A Message is still waiting for the outgoing Member

- **WHEN** a Message remains pending at reservation, claim, or settlement
- **THEN** the managed restart SHALL leave the outgoing seat unchanged

#### Scenario: A claimed restart expires without final confirmation

- **WHEN** the terminal exchange is lost or the replacement exits before seating is confirmed and the claim expires
- **THEN** the outstanding claim SHALL stop blocking new work for the recorded Member
- **AND** inspecting the restart SHALL report it as unseated and direct the coordinator to `azami team show TEAM`
- **AND** late confirmation SHALL leave the recorded seat unchanged
