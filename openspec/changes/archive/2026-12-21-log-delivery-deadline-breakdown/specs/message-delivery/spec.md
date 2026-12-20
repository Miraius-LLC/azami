## ADDED Requirements

### Requirement: Locate a native Delivery deadline before input

The Worker SHALL emit one structured diagnostic for a known native
Delivery deadline before input. It SHALL include the Delivery ID,
attempt start, Bind and Begin start offsets and durations when attempted,
permit time remaining at acknowledgement when available, and the last
stage. It SHALL omit input text, credentials, and pane contents.

#### Scenario: Admission or adapter work exhausts the budget

- **WHEN** native Delivery expires before input during admission, session reobservation, or endpoint preparation
- **THEN** the diagnostic identifies the last stage and includes the available admission timings
- **AND** the Worker keeps the existing Delivery disposition and recovery behavior

#### Scenario: A foreground retry reaches its own limit

- **WHEN** macOS Claude foreground reobservation uses its retry budget while the overall Delivery budget still has time
- **THEN** the Worker retains the selection diagnostic and its reobservation details

#### Scenario: The admission wait ends without a reply

- **WHEN** Bind or Begin reaches a known deadline without a conclusive reply
- **THEN** the deadline diagnostic preserves the unconfirmed admission outcome and advises checking the Delivery before resending
- **AND** an admission retry interrupted by Worker shutdown does not produce a deadline diagnostic

#### Scenario: The deadline expires after Begin acknowledges

- **WHEN** the Worker receives Begin's acknowledgement and the deadline expires before adapter invocation
- **THEN** the deadline diagnostic identifies the stage after acknowledgement

#### Scenario: Delivery sends input or has an uncertain handoff

- **WHEN** the Worker sends input successfully or may already have submitted it
- **THEN** it emits no pre-input deadline diagnostic for the attempt
