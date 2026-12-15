## ADDED Requirements

### Requirement: Explain an unresolved Task closure

The CLI SHALL explain what confirmation is pending when unresolved Delivery input blocks Task closure. It SHALL suggest retrying the same command once a matching Receipt is recorded and give a next step if confirmation is still missing.

#### Scenario: Task closure is refused before a Receipt arrives

- **WHEN** Task closure is refused because a Delivery remains unresolved
- **THEN** the CLI gives Receipt and recovery guidance in the selected language and retains the existing rejection code and exit

### Requirement: Distinguish past deferral from current recovery

The Team status terminal output SHALL identify an earlier deferral as history. Current delivery guidance SHALL reflect current evidence. Team status JSON SHALL retain its existing meanings.

#### Scenario: A deferred attempt recovered

- **WHEN** the successor has a recorded Receipt
- **THEN** Team status displays the earlier deferral as history without asking the user to wait for it

### Requirement: Report Worker installation outcomes

Repeated Worker installation SHALL distinguish an unchanged running Worker, a switched Worker, an unconfirmed switch, and a Worker left stopped.

#### Scenario: A running Worker's control socket is absent

- **WHEN** the installer cannot confirm a switch because the running Worker's control socket is absent
- **THEN** it reports the unconfirmed switch without changing the existing exit or restarting the Worker
