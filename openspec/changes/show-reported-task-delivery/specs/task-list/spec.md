## ADDED Requirements

### Requirement: Show a current Report when Task input is unconfirmed

The coordinator's Task list SHALL identify a recorded Progress or Result
for the same assignment when its automatic input outcome is unknown.
This display SHALL preserve the uncertain delivery state, Receipt evidence,
and existing recovery and closure decisions.

#### Scenario: A Report arrives before input is confirmed

- **WHEN** a Task Delivery has an unknown input outcome and its assignment has a Progress or Result
- **THEN** the coordinator's Task list shows that a Report was recorded and automatic input is unconfirmed
- **AND** no handoff or turn-start Receipt is inferred

#### Scenario: A Report belongs to another assignment

- **WHEN** a Task Delivery has an unknown input outcome and a Report belongs to a different assignment of the Task
- **THEN** the coordinator's Task list does not use that Report to explain this Delivery
