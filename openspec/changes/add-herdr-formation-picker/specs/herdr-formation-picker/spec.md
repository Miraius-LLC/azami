# Herdr Formation picker delta

## Purpose

Create a named Team with its initial seating and inspect authorized Team and
setup information from a single Herdr popup.

## ADDED Requirements

### Requirement: Open one Herdr-managed popup

The plugin SHALL expose one Herdr action that opens a centered terminal popup.
Its internal tabs SHALL be Picker, Teams and Settings. The user SHALL control
the launch binding. Herdr SHALL own host focus and the popup lifecycle.

#### Scenario: Open and navigate from an existing pane

- **WHEN** the user invokes the action from a pane
- **THEN** the popup uses the invoking workspace and pane as context and provides keyboard tab navigation
- **AND** changing tabs preserves the Picker draft and closing restores the previous Herdr focus
- **AND** the invoking context supplies no credentials or authority

#### Scenario: Herdr is already showing a modal

- **WHEN** Herdr refuses to open the popup because another modal is active
- **THEN** the launcher explains the refusal and asks the user to close the modal before trying again

### Requirement: Create a named Team from one confirmed draft

Picker SHALL use one explicitly selected Formation TOML, its declared Role order
and a required Team name. Only explicit Operator authority SHALL submit the
confirmed draft. The initial seats and Team creation SHALL commit as one command.

#### Scenario: Review and create a Team

- **WHEN** the Operator supplies a valid definition and name, selects eligible panes and confirms the placements
- **THEN** Picker submits one create request with the full initial seating and shows the resulting Team name and ID
- **AND** it uses the binding revision for each target and writes no partial seating if validation fails

#### Scenario: Keep Role choices while navigating

- **WHEN** the Operator moves between pane rows or tabs
- **THEN** Picker retains choices and cycles each eligible pane through Unassigned and the Roles in declaration order with Left and Right
- **AND** the reverse order is available and the coordinator Role keeps its declared label

#### Scenario: Require valid inputs and a valid draft

- **WHEN** the TOML or name is missing or invalid, the coordinator is unseated, or Role or pane selections conflict
- **THEN** Picker identifies the input or rows that need correction and offers a next step without submitting a write

#### Scenario: Cancel before submission

- **WHEN** the Operator exits the draft before confirming a create request
- **THEN** Picker discards it and the server receives no write

### Requirement: Use the shared observations and reject stale placements

Picker SHALL use the shared client's `ReadPickerView` for pane observations.
Only current eligible bindings with a revision SHALL be placement targets.
The Worker SHALL own native observation I/O.

#### Scenario: Observation is missing, pending or stale

- **WHEN** a pane has no usable observation, requires agent interaction, or has lost continuity
- **THEN** Picker distinguishes these conditions and gives the corresponding recovery step
- **AND** the pane cannot be confirmed while its binding is unavailable

#### Scenario: A selected binding changes

- **WHEN** a selected binding becomes stale or changes before submission completes
- **THEN** the server rejects the whole draft
- **AND** Picker refreshes the view and requests another review and confirmation
- **AND** an unrelated observation change leaves valid choices intact

### Requirement: Recover creation under the original authority

Picker SHALL preserve the confirmed intent, original Command ID, Team ID and
actor after a possible submission. It SHALL wait for inspection before offering
a safe manual retry and SHALL keep authority unchanged.

#### Scenario: Create response is lost

- **WHEN** the create outcome is uncertain
- **THEN** Picker shows the IDs and offers read-only inspection of the original Team under the original authority
- **AND** it does not submit a new create during recovery
- **AND** a retry under the existing idempotency contract uses the original input and returns a saved result if one exists

#### Scenario: The Operator credential or permission is unavailable

- **WHEN** the selected authority cannot perform creation or local policy disallows it
- **THEN** Picker identifies the applicable setup or policy check and submits no write
- **AND** it does not switch credentials

### Requirement: Inspect only authorized Teams

Teams SHALL list authorized active Teams by their authoritative names and
immutable IDs using the shared directory read. It SHALL fetch detail only for
the selected Team ID using the shared status read.

#### Scenario: Inspect a selected Team

- **WHEN** a caller selects a Team in an authorized directory page
- **THEN** the detail shows the permitted state, Roles, Members and vacancies available from the status read
- **AND** selection and refresh do not modify a Team

#### Scenario: Distinguish empty and unavailable data

- **WHEN** the directory or detail is empty, refused, fails to load, or contains unavailable observations
- **THEN** Teams renders the distinct outcome without broadening access or interpreting absent observations as stopped work

### Requirement: Inspect public settings and setup guidance

Settings SHALL display the effective public endpoint, language, authority mode
and settings sources or correction locations. It SHALL perform no writes to
local configuration or Herdr.

#### Scenario: Set up a launch binding and coexist with Auto Title

- **WHEN** the user reads setup guidance
- **THEN** it explains how to choose an unused binding and omits `prefix+f` and `prefix+a` as recommended bindings
- **AND** Auto Title guidance shows `HERDR_AUTO_TITLE_PANES=false` without changing the environment or a pane label

### Requirement: Keep typed data and localized diagnostics at the UI boundary

The popup SHALL use typed shared client and configuration data. It SHALL
localize controls and diagnostics in English and Japanese and omit credentials,
session IDs and internal revisions.

#### Scenario: Explain a failed action without exposing internals

- **WHEN** a popup action, read or creation fails
- **THEN** the selected language describes what stopped, why and what to do next
- **AND** any authorization-sensitive data remains within the existing access rules
