# operation-guidance Specification

## Purpose

Explain recorded outcomes and current recovery actions for Team, Task, Delivery, and Worker service commands.

## Requirements

### Requirement: Explain an unresolved Task closure

The CLI SHALL explain what confirmation is pending when unresolved Delivery input blocks Task closure.

#### Scenario: Task closure is refused before a Receipt arrives

- **WHEN** Task closure is refused because a Delivery remains unresolved and the current assignment has no Result
- **THEN** the CLI gives Receipt and recovery guidance in the selected language and retains the existing rejection code and exit

#### Scenario: A current Result is recorded while the input lease is active

- **WHEN** the CLI receives a lease refusal for ordinary Task close
- **THEN** it confirms the Result was recorded and advises retrying the same close after expiry

### Requirement: Distinguish past deferral from current recovery

Terminal Team status SHALL show unresolved delivery issues, including deferred deliveries and undelivered cancellation notices, without displaying settled delivery history. It SHALL distinguish awaiting input confirmation from an unknown input outcome. Team status JSON SHALL retain its existing fields and visibility.

#### Scenario: A deferred attempt recovered

- **WHEN** one attempt has a recorded Receipt and another still needs confirmation or recovery
- **THEN** Team status shows the unresolved attempt and omits the recovered history from text
- **AND** authorized Team status JSON still contains the delivery evidence

#### Scenario: Historical recovery rows fill the first page

- **WHEN** confirmed rows would fill the recovery limit ahead of unresolved work
- **THEN** the existing status read places unresolved deliveries and stopped deliveries for open Tasks ahead of history before applying that limit
- **AND** the order within each group is preserved and a stopped delivery for an open Task remains visible

#### Scenario: The caller needs a Receipt

- **WHEN** Team status points to history or an unresolved Task closure points to a Receipt
- **THEN** the suggested commands select the same Team
- **AND** the Receipt command uses JSON

### Requirement: Report Worker installation outcomes

Repeated Worker installation SHALL distinguish an unchanged running Worker, a switched Worker, an unconfirmed switch, and a Worker left stopped.

#### Scenario: A running Worker's control socket is absent

- **WHEN** the installer cannot confirm a switch because the running Worker's control socket is absent
- **THEN** it reports the unconfirmed switch without changing the existing exit or restarting the Worker

### Requirement: Guide callers using valid targets

The CLI SHALL point to Message write help when the destination syntax is invalid.
It SHALL recommend authorized Team inspection when a Team destination is unavailable
or changed, and suggest relaying through the caller's coordinator only when
cross-Team sending requires a coordinator.

#### Scenario: Address a displayed Team reference

- **WHEN** a coordinator sends a Message to the eight hexadecimal digits shown for an authorized Team
- **THEN** the send addresses that Team's coordinator through existing destination verification
- **AND** letter case does not change Team reference resolution

#### Scenario: Use a Command ID with a Task write

- **WHEN** a coordinator creates a Task with a Command ID and exactly one other Member is seated
- **THEN** omitting the recipient uses that Member
- **AND** a Report with a caller-supplied Command ID requires an explicit Task and explains that requirement before reading the body

#### Scenario: Close a selected Team

- **WHEN** a coordinator names a Team or supplies a short reference for a new close
- **THEN** the CLI uses the resolved immutable Team ID under the existing closure checks
- **AND** guidance for retrying an uncertain close uses the original immutable ID
