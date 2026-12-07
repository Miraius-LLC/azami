# Herdr Formation picker delta

## Purpose

The bundled Herdr plugin provides a keyboard-driven picker for starting a
Formation Run and managing the Members seated in a running Run.

## ADDED Requirements

### Requirement: Open the picker through Herdr's plugin host

The plugin SHALL declare workspace and pane actions and open the picker in
a Herdr-managed terminal popup with the invoking context. The picker SHALL
use the host popup for focus, input, and lifecycle.

#### Scenario: Open from the context of a pane

- **WHEN** the operator invokes the picker from a Herdr pane
- **THEN** the picker opens in a Herdr popup with the pane's workspace context
- **AND** closing the popup restores focus to the underlying Herdr view

#### Scenario: Herdr is already showing a modal

- **WHEN** Herdr cannot open the picker because another modal is active
- **THEN** the action reports that the picker can be opened after the modal closes

### Requirement: Use the picker to start and manage a Run

The picker SHALL use a selected Formation definition when starting a Run
and the active Run's Formation definition when editing seating. The picker
SHALL submit each confirmed draft as one command through
`extend-run-lifecycle`. The command SHALL include all initial seating
when starting a Run or all confirmed seating changes for an active Run.
The server SHALL validate the draft and either commit its Events and
outcome together or leave the Run and seating unchanged.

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

#### Scenario: Move a seated session within the same Run

- **WHEN** the operator moves an already seated session whose Member has
  no open Assignments to an available Role in the same Run and confirms
  the valid draft
- **THEN** the picker submits the source and destination as a move in the
  confirmed plan
- **AND** the server commits the new seating with the same Member
  seated once, in the destination Role

#### Scenario: A multi-pane change fails validation

- **WHEN** a confirmed draft adds, removes, or moves several panes and
  the server rejects any part of the draft
- **THEN** the picker shows why the draft could not be applied
- **AND** all seating remains as it was before the command

#### Scenario: The response to a confirmed draft is lost

- **WHEN** the picker retries after it cannot determine the outcome of a
  start or seating change
- **THEN** it sends the same command ID and unchanged intent
- **AND** a committed command returns its saved result without creating
  another Run or applying another seating change

#### Scenario: Open the picker without a definition

- **WHEN** the operator opens the start flow before choosing a Formation
  definition
- **THEN** the picker directs the operator to select a definition before
  editing or confirming seating

#### Scenario: The live seating changes during editing

- **WHEN** the server rejects the submitted draft's expected Run revision
  because the seating changed
- **THEN** the picker explains that the seating changed and asks the
  operator to review the refreshed choices before applying them
- **AND** the explanation omits the internal revision

### Requirement: Select pane Roles with arrow keys

Up and Down SHALL move focus between panes. Right SHALL cycle the focused
pane through Unassigned and the Formation's Roles in declaration order.
Left SHALL cycle in reverse. The picker SHALL display each Role's name.
Enter SHALL confirm the seating draft and Esc SHALL discard it. Role
selection SHALL use the arrow keys as its sole keyboard controls.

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

#### Scenario: Cancel a seating draft

- **WHEN** the operator changes a Role selection and presses Esc
- **THEN** the popup closes and discards the unapplied draft
- **AND** the server's Run and seating stay unchanged

#### Scenario: Two panes select the same Role

- **WHEN** two pane rows in the seating draft select the same Role
- **THEN** the picker marks both rows and prevents submission
- **AND** an existing occupant remains selected until the operator
  explicitly changes that row

#### Scenario: Review changes before applying seating

- **WHEN** the draft removes a pane or moves it to another Role
- **THEN** the picker displays the affected panes and choices before
  Enter can submit the draft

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

#### Scenario: An observation is missing or stale

- **WHEN** observation continuity is lost or the host cannot supply activity
- **THEN** the picker marks retained observations with lost continuity as
  stale and shows unavailable where there is no observation to display
- **AND** the pane identity and Role choice remain visible

#### Scenario: A pane becomes unavailable before application

- **WHEN** a selected pane becomes unavailable before the server applies the
  draft
- **THEN** the picker identifies the affected pane and offers a way to review
  the available panes before trying again

### Requirement: Observe Herdr panes through structured data

The Herdr adapter SHALL load pane, agent session, and activity observations
from a structured Herdr API snapshot and update them through one shared
event subscription for the open picker. It SHALL parse structured
responses as typed data and derive the pane-to-session binding from
Herdr's session reference. It SHALL refresh the snapshot when the event
view cannot be reconciled.
An optional account name SHALL appear only when it is bound to the pane's
current verified session.

#### Scenario: Pane activity changes while the picker is open

- **WHEN** a supported event updates a pane observed in the snapshot
- **THEN** the picker updates the pane's displayed activity
- **AND** it refreshes from a snapshot if it loses continuity with events

#### Scenario: An account name loses its verified binding

- **WHEN** a pane changes sessions or the account association becomes unverifiable
- **THEN** the picker omits the account name

### Requirement: Show a held or unconfirmed Message delivery

The picker SHALL display the outcome from the Message delivery contract.
The Worker adapter SHALL send text only through an operation that guarantees
the intended agent session at send time. A pane observation SHALL NOT serve
as proof of the session for a later send.

#### Scenario: The target cannot be guaranteed at send time

- **WHEN** the host lacks a guarded text route or the guarded operation
  cannot send to the intended session because the pane has changed sessions
- **THEN** the Delivery remains visibly held without sending text to the pane
- **AND** the Worker reports the outcome even if the picker is closed
- **AND** refreshing the picker does not send or retarget the Message

#### Scenario: The result of a guarded send is unknown

- **WHEN** the Worker cannot establish the result of a guarded text send
- **THEN** it reports an unconfirmed Delivery without retrying it
- **AND** an open picker displays that outcome

### Requirement: Confirm destructive Run actions separately

The picker SHALL place destructive Run actions, including disbanding a Run,
outside the seating confirmation. The plugin SHALL expose disbanding as a
separate Herdr action. Each destructive action SHALL require explicit
confirmation that identifies the unique Run and describes the consequence.
The confirmation SHALL default to cancellation.

#### Scenario: Apply seating with Enter

- **WHEN** the operator presses Enter while editing seating
- **THEN** the picker submits the seating draft and leaves the Run active

#### Scenario: Disband a running Run

- **WHEN** the operator invokes the separate Herdr disband action and
  the target Run is selected
- **THEN** the popup shows the Formation ID and unique Run ID with
  cancellation focused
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
