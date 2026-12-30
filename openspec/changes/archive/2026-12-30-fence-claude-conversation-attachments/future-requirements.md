# Future Claude attachment fencing requirements

These requirements apply only to a future qualified route. The
[next-release checklist](../../../../docs/roadmap/v0-0-3.md#next-release-verification)
tracks qualification before enablement.

## member-identity

### Requirement: Keep Claude Member authorization current through execution

A macOS stock Claude Code seat qualified for future attachment fencing SHALL require positive evidence of the current conversation attachment. The Server SHALL compare its nonreusable attachment generation with the generation in the preparation or active read scope at the final handoff of protected content and at Member write commit. The final decision and withdrawal of the attachment SHALL be ordered by the same Server authorization boundary.

#### Scenario: Switch conversations after preparation

- **GIVEN** attachment fencing is enabled and a Task read or Result write was prepared for conversation A
- **WHEN** an independently established clear or resume changes the current conversation before the operation reaches its final authorization
- **THEN** Azami releases no Task content and records no Result under A's preparation
- **AND** this applies to implicit and explicit seat selection and later pages of a held read

#### Scenario: Return to the same conversation

- **GIVEN** attachment fencing is enabled and the active conversation changes from A to B and returns to A in the same pane and PID
- **WHEN** a command presents proof prepared for the first attachment to A
- **THEN** the proof is rejected even if the UUID and socket are unchanged
- **AND** a delayed event proved to belong to the retired attachment is ignored
- **AND** an event whose origin or order is ambiguous suspends authorization until the attachment is verified again

#### Scenario: Receive no transition notification

- **GIVEN** attachment fencing is enabled and all existing cached observations still name A and reliable current attachment evidence is unavailable
- **WHEN** an operation requests Task content or attempts to commit a Result
- **THEN** the operation is refused before releasing protected content or committing the Result
- **AND** a localized diagnostic explains the uncertainty and gives a recheck or authorized recovery step

#### Scenario: Compact the same verified attachment

- **GIVEN** attachment fencing is enabled
- **WHEN** Claude compacts the conversation and current evidence confirms the same attachment generation and UUID
- **THEN** ordinarily authorized reads and writes continue
- **AND** the compact lifecycle event alone does not retire the generation

#### Scenario: Lose the client reply after a write starts

- **GIVEN** attachment fencing is enabled and a Member write passes the final generation check while holding the existing Ledger writer
- **WHEN** the client disconnects or the COMMIT reply is lost
- **THEN** the Server orders completion against withdrawal or fences the unresolved write against later commit
- **AND** Azami retains the original Command ID for authorized reconciliation and does not infer rollback from the missing reply

#### Scenario: Retire authority while a read is staged

- **GIVEN** attachment fencing is enabled and a protected response is staged privately
- **WHEN** withdrawal wins before the sender takes ownership of the response
- **THEN** Azami discards the staged response without handing it to the sender
- **AND** retirement leaves placement and existing authorized seat recovery paths intact

### Requirement: Use one final attachment check across Claude Member routes

For a seat with attachment fencing enabled, Task read and list, each held read page, explicit Message read, Member Command ID lookup, and Result and Progress writes SHALL use the corresponding final attachment check. The Server SHALL reject current-seat credentials and standalone or legacy paths that bypass that check.

#### Scenario: Use a previously issued seat credential

- **GIVEN** attachment fencing is enabled and a current-seat credential was issued to an attachment that has since retired
- **WHEN** a caller uses the credential for a protected operation through a standalone or legacy path
- **THEN** Azami refuses the operation before releasing payload or committing a write

## message-delivery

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
