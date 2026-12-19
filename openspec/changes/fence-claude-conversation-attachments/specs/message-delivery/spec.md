## ADDED Requirements

### Requirement: Admit Claude Delivery input for the current attachment only

The Server SHALL authorize new native input for a qualified macOS stock Claude Code seat only while positive evidence verifies the exact expected conversation attachment. The attachment transition and final input admission SHALL be ordered by the same Server authorization boundary.

#### Scenario: Prepare input for a retired or unverifiable attachment

- **GIVEN** a Delivery is offered or bound for an attachment to conversation A
- **WHEN** that attachment is retired or cannot be verified before the Server reaches the final input decision
- **THEN** no input admission or private Message body is issued under the old evidence
- **AND** an offer or preparation does not authorize a new attempt after a return to the same UUID
- **AND** the Worker reports the existing deferral with a reason that leads to rechecking or recovering the seat

#### Scenario: Complete an admission before retirement

- **WHEN** a valid admission commits before attachment retirement
- **THEN** existing rules account for that original attempt and its correlated Receipt or uncertain outcome
- **AND** a later attachment grants no authority to reuse that admission for a new input attempt
