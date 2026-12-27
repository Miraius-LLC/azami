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

### Requirement: Replace an exited dedicated Codex conversation on request

After a dedicated Codex child exits successfully, its terminal guardian
SHALL remain available for an explicit fresh restart. The existing managed
reservation SHALL require a verified coordinator, the same terminal and
previous conversation, and a seat without unresolved work.

#### Scenario: A coordinator requests a fresh Codex Member

- **WHEN** a verified coordinator runs `member move MEMBER --fresh` after the dedicated Codex child exits
- **THEN** the same terminal guardian starts a new conversation and the existing seating writer transfers the Role to a new Member only after verifying that launch
- **AND** the new conversation keeps the explicit profile, model, and supported runtime settings without replaying the previous conversation selection or initial input

#### Scenario: A different window or conversation attempts to claim the restart

- **WHEN** exit evidence comes from a different window or previous conversation
- **THEN** the restart remains unclaimed

#### Scenario: A Message is still waiting for the outgoing Member

- **WHEN** a Message remains pending at reservation, claim, or settlement
- **THEN** the managed restart SHALL leave the outgoing seat unchanged

#### Scenario: The claimed Codex restart cannot establish the new seat

- **WHEN** the launch directory cannot be prepared or startup verification ends without a new seat
- **THEN** the guardian SHALL report the restart as unseated and explain the outcome in the terminal

#### Scenario: A claimed restart expires without final confirmation

- **WHEN** the terminal exchange is lost or the replacement exits before seating is confirmed and the claim expires
- **THEN** the outstanding claim SHALL stop blocking new work for the recorded Member
- **AND** inspecting the restart SHALL report it as unseated and direct the coordinator to `azami team show TEAM`
- **AND** late confirmation SHALL leave the recorded seat unchanged
