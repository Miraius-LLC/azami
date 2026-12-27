## ADDED Requirements

### Requirement: Deliver a cancellation notice under its own eligibility

A cancellation Message SHALL have an explicit purpose and reference the committed cancellation, Task, recipient, and captured destination. Only that notice SHALL be eligible after cancellation; ordinary work Delivery remains ineligible. New input SHALL require an active Run and the same verified recipient/session binding. Cancellation SHALL NOT authorize runtime interruption or rollback.

#### Scenario: Deliver after Task cancellation

- **WHEN** the committed notice has a verified native route to its captured recipient and session
- **THEN** the Worker can admit and submit that notice despite the Task being canceled
- **AND** it uses the common input permission, correlation frame, and Receipt rules
- **AND** neither an old work Delivery nor a client-supplied arbitrary notice gains eligibility

#### Scenario: Reject a changed destination

- **WHEN** the Member or session binding has changed since cancellation
- **THEN** the system defers the notice without submitting to the replacement session
- **AND** it retains the cancellation and deferral for authorized readers without silently retargeting

#### Scenario: Have no destination to capture

- **WHEN** cancellation has no current recipient binding that can be captured
- **THEN** the cancellation and notice remain durable with an explicit no-destination deferral
- **AND** later seating does not automatically retarget the notice

#### Scenario: Replay a notice for a seat awaiting its first conversation

- **WHEN** a cancellation notice records the Node, pane, and empty session of a seat awaiting its first conversation
- **THEN** the Team history remains readable even though the notice Event does not store a window ID
- **AND** replay still requires the recorded Node, pane, and session to match the placement at cancellation

### Requirement: Preserve notice evidence independently of work state

Cancellation notice Delivery SHALL preserve the existing stages, Receipt provenance, unknown-input fencing, and reconciliation rules. Notice registration, handoff, turn acceptance, and cessation of prior work SHALL remain distinct facts. Existing status and inbox SHALL associate notice evidence with its Delivery purpose and canceled Task.

#### Scenario: Observe notice turn acceptance

- **WHEN** matching provider evidence establishes acceptance of the cancellation notice
- **THEN** the system records `turn_started` for that notice only
- **AND** it neither records that prior work stopped nor changes an earlier work Delivery's Receipts

#### Scenario: Lose confirmation of input

- **WHEN** the native handoff may have submitted the notice but no Receipt confirms acceptance
- **THEN** the outcome remains unknown and the system neither repeats input nor falls back to another route
- **AND** existing lease, explicit abandonment, and read-only reconciliation rules apply

### Requirement: Render cancellation as a notice rather than new work

The Worker SHALL render the cancellation notice with Run, Member, canceled Task, recorded reason, an inbox command, and its original Delivery frame. It SHALL say that the Task is canceled, no further work or Report is requested for it, and existing authorized replacement work is unaffected. It SHALL omit the ordinary Task result-report instruction and SHALL NOT imply that tools have stopped.

#### Scenario: Receive a notice while waiting on an old question

- **WHEN** the agent runtime exposes the cancellation input to the Member
- **THEN** its text identifies the obsolete Task and directs the Member to refresh its inbox for current work
- **AND** it does not request a reply to the obsolete question or a Report on the canceled Task
- **AND** the reason remains verbatim while generated guidance follows existing presentation-language rules
