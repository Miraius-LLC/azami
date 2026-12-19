## ADDED Requirements

### Requirement: Retain and document stock Claude Delivery in v0.0.3

v0.0.3 SHALL keep the existing stock Claude Code automatic input routes and Delivery checks. The user guide SHALL describe missed or unexpectedly late input after a conversation switch and direct users to inspect Delivery before acting on it again.

#### Scenario: Delivery is outstanding during a conversation switch

- **WHEN** a user switches away from a conversation with outstanding Delivery
- **THEN** the guide explains that the input can be missed or can arrive after returning to the original conversation
- **AND** it points to existing commands to inspect the Delivery and continue outstanding Tasks without resending uncertain input

### Requirement: Admit Claude Delivery input for the current attachment only

The Server SHALL authorize new native input for a macOS stock Claude Code seat with attachment fencing enabled only while positive evidence verifies the exact expected conversation attachment. The attachment transition and final input admission SHALL be ordered by the same Server authorization boundary.

#### Scenario: Prepare input for a retired or unverifiable attachment

- **GIVEN** attachment fencing is enabled and a Delivery is offered or bound for an attachment to conversation A
- **WHEN** that attachment is retired or cannot be verified before the Server reaches the final input decision
- **THEN** no input admission or private Message body is issued under the old evidence
- **AND** an offer or preparation does not authorize a new attempt after a return to the same UUID
- **AND** the Worker reports the existing deferral with a reason that leads to rechecking or recovering the seat

#### Scenario: Complete an admission before retirement

- **GIVEN** attachment fencing is enabled
- **WHEN** a valid admission commits before attachment retirement
- **THEN** existing rules account for that original attempt and its correlated Receipt or uncertain outcome
- **AND** a later attachment grants no authority to reuse that admission for a new input attempt

### Requirement: Bind Claude provider acceptance to the admitted attachment

For a seat with attachment fencing enabled, a committed admission SHALL authorize only the original attempt. The provider SHALL bind actual acceptance to the admitted attachment generation. The fence SHALL be enabled for automatic input only after that binding is verified through acceptance.

#### Scenario: Return to the same UUID after admission and before sending

- **GIVEN** attachment fencing is enabled and the Server has committed an admission for the first attachment to A and the attempt is paused before sending
- **WHEN** Claude switches A to B to A with the original pane, PID, socket and UUID and the attempt resumes
- **THEN** the new attachment receives no input and produces no Receipt for that attempt

#### Scenario: Lose the provider acceptance outcome

- **GIVEN** attachment fencing is enabled and input may have reached the provider under a valid admission
- **WHEN** acceptance cannot be determined
- **THEN** Azami SHALL keep the original attempt for existing reconciliation and SHALL NOT resend it
- **AND** any matching Receipt reconciles the original attempt only
