## ADDED Requirements

### Requirement: Settle expired unknown Delivery input automatically

After the admitted input lease and grace period elapse, the Server SHALL
record any still-unknown outcome once for that Delivery and notify the
original sender through the existing Delivery notice path. This SHALL
happen without an operator or Member command.

#### Scenario: The Server settles an expired admission without a caller

- **WHEN** the lease and grace have elapsed and an admitted Delivery still has neither confirmed input nor confirmed non-submission
- **THEN** the Server records an unknown outcome attributable to the Server and linked to the original admission
- **AND** it queues one notice for the original sender under the existing visibility rules
- **AND** it keeps the Task and Team states, creates no Receipt, and grants no new input attempt

#### Scenario: Wait for the lease and grace

- **WHEN** either period has yet to elapse, including across Server restart
- **THEN** the Server leaves the admission unresolved and queues no expiry notice

#### Scenario: Known evidence and settlement race

- **WHEN** a matching Receipt or confirmed non-submission commits first
- **THEN** the Server preserves that evidence and records no unknown outcome for that admission
- **AND** when settlement commits first, the Server still accepts a matching late Receipt as evidence, including after Team end
- **AND** repeated settlement and Receipt processing preserve one recorded settlement and one notice and authorize no new input based on the unknown outcome

#### Scenario: Guide a sender or coordinator inspecting an unresolved Delivery

- **WHEN** an authorized caller inspects a Delivery or a lifecycle command reports unresolved input
- **THEN** the CLI gives the known status and explains that the Server settles expired unknown input automatically
- **AND** the CLI offers no manual input-abandonment command

## REMOVED Requirements

### Requirement: Recover unresolved Delivery input from the coordinator seat

**Reason**: The Server can record an expired unknown outcome and notify
the original sender without requiring the coordinator to re-enter the
Delivery identity and reason.

**Migration**: Inspect the Delivery's state and allow the Server to
settle the admission after the lease and grace period. Previously
recorded outcomes remain readable.
