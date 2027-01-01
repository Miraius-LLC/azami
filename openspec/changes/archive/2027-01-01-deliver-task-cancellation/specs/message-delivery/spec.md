## ADDED Requirements

### Requirement: Deliver a cancellation notice under its own eligibility

A cancellation notice SHALL identify its purpose, canceled Task, Member, and the destination recorded at cancellation. It SHALL be the only Delivery eligible for a canceled Task. New input SHALL require an active Team and the same verified destination. A notice SHALL NOT interrupt tools or roll back their effects.

#### Scenario: Deliver after Task cancellation

- **WHEN** the notice's recorded destination is still verified and supports direct input
- **THEN** the Worker can deliver the notice although the Task is canceled
- **AND** it uses the same input admission, correlation frame, and Receipt rules as other Deliveries

#### Scenario: The destination changed

- **WHEN** the Member's seat changed after cancellation and before notice input was admitted
- **THEN** the notice is not submitted to the replacement conversation
- **AND** authorized readers can still see the cancellation and that the destination changed

#### Scenario: The Member had no destination

- **WHEN** the canceled Task's Member has no seat that can be recorded
- **THEN** the cancellation and notice stay recorded and reads show that the notice has no destination
- **AND** later seating does not assign one

#### Scenario: Replay a notice for a seat awaiting its first conversation

- **WHEN** a cancellation notice records the Node, pane, and empty session of a seat awaiting its first conversation
- **THEN** the Team history remains readable although the notice Event does not store a window ID
- **AND** replay still requires the recorded Node, pane, and session to match the placement at cancellation

#### Scenario: The Worker does not support cancellation notices

- **WHEN** the destination's Worker does not advertise support for cancellation notices
- **THEN** the notice is deferred without input and reads identify the unsupported Worker
- **AND** the next Task for that window can still be delivered

### Requirement: Keep notice evidence independent of the canceled work

Notice registration, input, and turn start SHALL remain facts about the notice. They SHALL NOT change an earlier work Delivery's Receipts or establish that the work stopped.

#### Scenario: The notice starts a turn

- **WHEN** matching evidence shows that the cancellation notice started a turn
- **THEN** the Server records `turn_started` for that notice only
- **AND** the original work Delivery's Receipts are unchanged

#### Scenario: Notice input is unconfirmed

- **WHEN** the notice may have been submitted and no Receipt confirms it
- **THEN** its outcome remains unknown and the notice is neither submitted again nor moved to another route
- **AND** the Server settles the expired input under the existing automatic rule

### Requirement: Render a cancellation as a notice rather than new work

The Worker SHALL render a cancellation notice with the canceled Task, any supplied reason, the Task history command, and its Delivery frame. It SHALL say that no further work or Report is requested for that Task, that authorized replacement work is unaffected, and that the notice does not stop running tools. It SHALL omit the Result instruction used for work.

#### Scenario: The agent reads a cancellation notice

- **WHEN** the agent receives the cancellation input
- **THEN** the text identifies the canceled Task and points to `azami task list --all`
- **AND** any supplied reason is unchanged while the surrounding guidance uses the presentation language
