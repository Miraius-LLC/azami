## MODIFIED Requirements

### Requirement: Settle expired unknown Delivery input automatically

After the admitted input lease and grace period elapse, the Server SHALL
record any still-unknown outcome once for that Delivery without an operator
or Member command. The Server SHALL expose the outcome for Task input in
Task and Team status under the existing visibility rules. For Message
input, it SHALL notify the original sender through the existing Delivery
notice path.

#### Scenario: The Server settles an expired admission without a caller

- **WHEN** the lease and grace have elapsed and an admitted Task Delivery still has neither confirmed input nor confirmed non-submission
- **THEN** the Server records an unknown outcome attributable to the Server and linked to the original admission
- **AND** Task and Team status show the outcome to authorized callers
- **AND** the Server queues no notice for that expiry, keeps the Task and Team states, creates no Receipt, and grants no new input attempt

#### Scenario: The Server settles expired Message input

- **WHEN** the lease and grace have elapsed and admitted Message input still has neither confirmed input nor confirmed non-submission
- **THEN** the Server records the unknown outcome and queues one notice for the original sender under the existing visibility rules

#### Scenario: A previous version queued a Task expiry notice

- **WHEN** direct delivery reads a waiting notice for automatic Task input expiry written by a previous version
- **THEN** the Server excludes the notice from direct delivery and retains its Ledger evidence

#### Scenario: Wait for the lease and grace

- **WHEN** either period has yet to elapse, including across Server restart
- **THEN** the Server leaves the admission unresolved and queues no expiry notice

#### Scenario: Known evidence and settlement race

- **WHEN** a matching Receipt or confirmed non-submission commits first
- **THEN** the Server preserves that evidence and records no unknown outcome for that admission
- **AND** when settlement commits first, the Server still accepts a matching late Receipt as evidence, including after Team end
- **AND** repeated settlement and Receipt processing preserve one recorded settlement, at most one Message expiry notice, and authorize no new input based on the unknown outcome

#### Scenario: Guide a sender or coordinator inspecting an unresolved Delivery

- **WHEN** an authorized caller inspects a Delivery or a lifecycle command reports unresolved input
- **THEN** the CLI gives the known status and explains that the Server settles expired unknown input automatically
- **AND** the CLI offers no manual input-abandonment command
