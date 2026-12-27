# window-first-seating Specification

## Purpose

Reserve a seat for a verified window and attach its first verified conversation without giving an unobserved conversation input authority.

## Requirements

### Requirement: Seat a window before its first conversation

The Server SHALL allow authorized Team creation and Member addition to select a distinct, currently verified window when its conversation is unknown. It SHALL reject stale or duplicate selections and selections whose window has closed or been replaced.

#### Scenario: Select a newly opened window

- **WHEN** an authorized caller selects a current window without a conversation
- **THEN** the Team records the seat against that window's identity

#### Scenario: Select a window from the Picker or CLI

- **WHEN** a person selects a Member's window in the Picker, including when adding to an existing Team
- **THEN** an eligible window without a conversation SHALL use the same list and controls as a window with a conversation
- **AND** `member add` and `team create --seat` SHALL accept a unique, explicitly named Member window without a conversation
- **AND** the coordinator SHALL use a verified conversation
- **AND** automatic CLI selection SHALL still require a verified conversation

### Requirement: Keep working windows free of seating input

Creating a Team SHALL notify only its coordinator. Adding a Member SHALL send no seating input to the selected working window.

#### Scenario: Seat a Member's window

- **WHEN** Team creation or Member addition commits a seat
- **THEN** no seating notice enters the Member's window

### Requirement: Attach the first verified conversation once

The Server SHALL attach the currently verified conversation of the selected window and placement when the pending seat is committed to a conversation. It SHALL keep work and its body recorded and report waiting reasons in text and JSON. Normal input authorization and Receipts SHALL require attachment. If a write fails temporarily, a subsequent Worker heartbeat SHALL retry while the window and its conversation are verifiable and the seat is still pending.

#### Scenario: Observe the conversation after seating

- **WHEN** the Worker first verifies a conversation in the same current window
- **THEN** the Server attaches it to the seat once and resumes normal delivery for that placement

#### Scenario: The attachment write fails temporarily

- **WHEN** a temporary write failure leaves the seat pending and the next heartbeat still has the same verified window and conversation
- **THEN** the Server retries the attachment and resumes delivery after it commits

#### Scenario: The same window starts another conversation before attachment commits

- **WHEN** conversation A was observed but the same window has switched to conversation B before the attachment is committed
- **THEN** the Server attaches B once and resumes delivery to that window
- **AND** the pending placement grants no Member authority or normal Delivery to A

#### Scenario: The window changes before the conversation is known

- **WHEN** a different window appears at the same pane address
- **THEN** the pending seat and its work remain bound to the original window
