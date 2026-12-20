## ADDED Requirements

### Requirement: Seat a window before its first conversation

The Server SHALL allow authorized Team creation and Member addition to select a distinct, currently verified window when its conversation is unknown. It SHALL reject stale or duplicate selections and selections whose window has closed or been replaced.

#### Scenario: Select a newly opened window

- **WHEN** an authorized caller selects a current window without a conversation
- **THEN** the Team records the seat against that window's identity

### Requirement: Attach the first verified conversation once

The Server SHALL attach the first observed conversation that is verified for the same current window and placement. It SHALL keep work and its body recorded while the conversation is unknown, report that waiting reason in text and JSON, and withhold input authorization and Receipts until the conversation is verified.

#### Scenario: Observe the conversation after seating

- **WHEN** the Worker first verifies a conversation in the same current window
- **THEN** the Server attaches it to the seat once and resumes normal delivery for that placement

#### Scenario: The window changes before the conversation is known

- **WHEN** a different window appears at the same pane address
- **THEN** the pending seat and its work remain bound to the original window
