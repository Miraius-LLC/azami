## ADDED Requirements

### Requirement: Locate a native Delivery deadline before input

The Worker SHALL emit one structured deadline diagnostic for a native
Delivery attempt when it knows its deadline expired before submitting
input. The diagnostic SHALL carry the Delivery ID, attempt start time,
Bind and Begin elapsed milliseconds when attempted, the remaining input
permit at acknowledgement when available, and the last stage. It SHALL
omit input text, credentials, and pane contents.

#### Scenario: Admission or adapter work exhausts the budget

- **WHEN** native Delivery expires before input during admission, session reobservation, or endpoint preparation
- **THEN** the diagnostic identifies the last stage and includes the available admission timings
- **AND** the Worker keeps the existing Delivery disposition and recovery behavior

#### Scenario: Delivery sends input or has an uncertain handoff

- **WHEN** the Worker sends input successfully or may already have submitted it
- **THEN** it emits no pre-input deadline diagnostic for the attempt
