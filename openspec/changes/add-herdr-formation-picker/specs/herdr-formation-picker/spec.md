# Herdr Formation picker delta

## Purpose

The bundled Herdr plugin provides a keyboard-driven picker for starting a
Formation Run and managing the Members seated in a running Run.

## ADDED Requirements

### Requirement: Use the picker to start and manage a Run

The picker SHALL use a selected Formation definition when starting a Run
and the active Run's Formation definition when editing seating. The server
SHALL validate permissions and seating before applying a confirmed draft.

#### Scenario: Start a Run from a selected definition

- **WHEN** the operator selects a Formation definition, chooses panes for
  its Roles, and confirms the draft
- **THEN** the picker starts a Run with the selected seating and shows the
  result returned by the server

#### Scenario: Change the seating of a running Run

- **WHEN** an authorized operator opens a running Run in the picker
- **THEN** the picker shows its current seating as the starting draft
- **AND** the operator can confirm changes that add, remove, or move panes
  within the Run's Roles

#### Scenario: Open the picker without a definition

- **WHEN** the operator opens the start flow before choosing a Formation
  definition
- **THEN** the picker directs the operator to select a definition before
  editing or confirming seating

#### Scenario: The live seating changes during editing

- **WHEN** the draft is based on seating that changed before confirmation
- **THEN** the picker explains that the seating changed and asks the
  operator to review the refreshed choices before applying them

### Requirement: Select pane Roles with arrow keys

Up and Down SHALL move focus between panes. Right SHALL cycle the focused
pane through Unassigned and the Formation's Roles in declaration order.
Left SHALL cycle in reverse. The picker SHALL display each Role's name.
Enter SHALL confirm the seating draft. Role selection SHALL use the arrow
keys as its sole keyboard controls.

#### Scenario: Move through declared Roles in both directions

- **WHEN** the definition declares Roles named Lead, Build, and Verify in
  that order and the focused pane is Unassigned
- **THEN** Right cycles through Lead, Build, Verify, and Unassigned
- **AND** Left from Unassigned selects Verify
- **AND** the same Role labels appear even when Lead is the coordinator Role

#### Scenario: Change focus before confirming

- **WHEN** the operator changes a pane's draft Role and presses Down
- **THEN** focus moves to another pane and the first pane's draft choice
  remains in the picker
- **AND** the Run changes only after the operator confirms the draft

### Requirement: Show choices, pane activity, and results

The picker SHALL show pane identity, current activity when available, Role
choices, and the result of a confirmed action. It SHALL show shared agent
and model values once and highlight differences on the affected rows.
Visible text SHALL explain choices, outcomes, and recovery actions.
Internal ledger versions and storage locations SHALL remain hidden.

#### Scenario: Panes share an agent and differ in model

- **WHEN** all visible panes use the same agent and one uses a different model
- **THEN** the agent is shown once and the different model is shown on the
  affected row

#### Scenario: An observation is missing

- **WHEN** current activity is unavailable for a pane
- **THEN** the picker shows that activity is unknown and continues to show
  its identity and Role choice

#### Scenario: A pane becomes unavailable before application

- **WHEN** a selected pane becomes unavailable before the server applies the
  draft
- **THEN** the picker identifies the affected pane and offers a way to review
  the available panes before trying again

### Requirement: Confirm destructive Run actions separately

The picker SHALL place destructive Run actions, including disbanding a Run,
outside the seating confirmation. Each destructive action SHALL require
explicit confirmation that identifies the Run and describes the consequence.
The confirmation SHALL default to cancellation.

#### Scenario: Apply seating with Enter

- **WHEN** the operator presses Enter while editing seating
- **THEN** the picker submits the seating draft and leaves the Run active

#### Scenario: Disband a running Run

- **WHEN** the operator opens the disband action for the running Run
- **THEN** the picker shows a separate confirmation with cancellation focused
- **AND** the Run ends only if the operator explicitly selects and confirms
  the disband action

### Requirement: Localize the picker in English and Japanese

The picker SHALL resolve its interface labels, help, confirmations, and
results through the shared localization defined by `add-localized-messages`.
English and Japanese SHALL both cover the picker flow. Formation Role names
and pane titles SHALL retain their supplied text.

#### Scenario: Open and confirm in Japanese

- **WHEN** the operator opens the picker in Japanese and applies a draft
- **THEN** the picker renders controls and the result in Japanese
- **AND** the Role names defined in the Formation are displayed unchanged

### Requirement: Keep picker presentation at the integration boundary

The picker renderer SHALL own its interface text and map its display values
to the shared packages' public message APIs. The Herdr adapter SHALL own
pane delivery. The shared packages SHALL remain independent of the
Formation domain and the Herdr plugin.

#### Scenario: Render a Role and deliver a message to a Herdr pane

- **WHEN** the picker displays a Role and a result must reach a Herdr pane
- **THEN** the renderer supplies the Role name as data to the public message
  API and the Herdr adapter handles pane delivery
- **AND** the shared packages require only generic message keys and values
