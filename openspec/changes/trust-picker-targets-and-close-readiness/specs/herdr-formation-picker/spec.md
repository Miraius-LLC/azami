## MODIFIED Requirements

### Requirement: Review and close the current Team

The Picker SHALL let the current Coordinator review closing their Team. It SHALL
use the Server’s close readiness and the reviewed seating revision. A Task
summary that cannot be displayed SHALL be marked as unavailable. The Picker SHALL explain how to resolve
unfinished Tasks, including Tasks with a Report still awaiting closure. Closing
the Team keeps the windows and conversations open.

#### Scenario: Review with missing Task descriptions

- **WHEN** a Task description is unavailable in the review
- **THEN** Picker marks the missing description and uses the Server’s close readiness
- **AND** a refusal includes a reason and the CLI command for the same Team and Member authority

#### Scenario: Confirm a Team close

- **WHEN** the Coordinator confirms closure of a Team without unfinished work
- **THEN** the Server records a localized one-line notice for each current seat using existing Messages
- **AND** it waits at most five seconds for pane handoff before attempting Close under the existing writer checks
- **AND** it reports the seats for which handoff was unconfirmed without preventing closure

#### Scenario: An assignment arrives while the notices are being delivered

- **WHEN** the final Close refuses after the original notices were recorded
- **THEN** the Team remains active and the Server records one localized cancellation notice for the same seats
- **AND** repeating the same confirmation does not record duplicate notices or closure

#### Scenario: Seating changes before a Picker confirmation

- **WHEN** the seating revision captured in the confirmation differs from the writer's current revision
- **THEN** the Server refuses before recording any notices
- **AND** the Picker requests a fresh review of the current seats

#### Scenario: Seating changes while the notices are being delivered

- **WHEN** a Member is seated, unseated, or placed again before the Close writer runs
- **THEN** Close refuses and the Picker requests a fresh review of the current seats
- **AND** the Server withdraws the advance notices that could still be offered
- **AND** it corrects notices with confirmed or possible handoff at the original placements
- **AND** the result lists the original Roles whose corrections are unconfirmed, including departed or replaced seats
- **AND** after withdrawal commits, the Server waits for correction handoff only within the original five-second budget

#### Scenario: A closure has no fresh notice result

- **WHEN** the Client reconciles the original committed Command ID or uses a Server without closure notices
- **THEN** the result distinguishes the unavailable per-seat outcomes from a Server that sent no notices
- **AND** the Client still reports the successful Close

### Requirement: Inspect and extend a seated Team

Picker SHALL show the invoking Team's authorized seat roster and join it
to local windows by Node and pane identity. A seated coordinator SHALL
select vacant windows with Space, choose Roles, and explicitly confirm
the complete addition. Picker SHALL submit the existing add-only
seating command using the selected binding revisions and its original
Command ID until the outcome is known.

#### Scenario: Open from a regular Member

- **WHEN** the invoking window belongs to a Member without seating authority
- **THEN** Picker shows only the Team information available to that Member
- **AND** it never submits an addition using separately saved Operator credentials

#### Scenario: The response is lost after confirmation

- **WHEN** transport fails after the addition may have committed
- **THEN** Picker reconciles the original Command ID against the confirmed targets, including after a window is renamed
- **AND** the same Command ID with different Role-to-window assignments is rejected

#### Scenario: Add distinct windows with the same label

- **WHEN** the coordinator selects windows whose display labels match
- **THEN** distinct Node and pane identities can be confirmed, and the review shows those identities beside the labels
- **AND** both the window list and the review show the same row reference at the minimum review width
- **AND** a repeated target cannot be confirmed
