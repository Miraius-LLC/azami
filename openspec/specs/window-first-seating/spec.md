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

### Requirement: Submit first input through a capable adapter

The Server SHALL authorize at most one first input at a time to the verified window. The reservation SHALL be shared by Tasks and Messages. The adapter SHALL submit the body only after the terminal host affirmatively identifies the intended window as idle immediately before submission. The Server SHALL retain the reservation after a possible submission and allow only receipt reconciliation for the same Delivery ID. A definitive before-input refusal SHALL permit reevaluation.

#### Scenario: Work reaches a new window

- **WHEN** a first Task or Message is waiting and a capable adapter confirms the current window is visibly idle
- **THEN** the adapter submits the body with a reference that the receiving conversation can confirm
- **AND** an existing draft does not prevent the reference from being recognized

#### Scenario: The window is not verified for seating

- **WHEN** the current adapter observation does not affirm that the window can be seated
- **THEN** the Server does not reserve or authorize first input for that observation
- **AND** the Task or Message remains available for reevaluation when the window is verified

#### Scenario: A confirmation is open

- **WHEN** the terminal host cannot affirm that the current window is idle
- **THEN** the adapter leaves the input untouched and waits to reevaluate readiness

#### Scenario: The Worker loses the submission response

- **WHEN** the result is unknown and the conversation attaches before the Worker is replaced
- **THEN** the original Delivery ID remains receipt-only on both routes

#### Scenario: A new seat uses the same window

- **WHEN** a Team closes and a new Team seats the same window before its conversation starts
- **THEN** an earlier Delivery cannot block the new seat's first input
- **AND** the earlier Delivery remains receipt-only if input could have occurred

#### Scenario: A waiting Message expires

- **WHEN** the stored Message body expires before first input begins
- **THEN** the Worker leaves the window untouched
