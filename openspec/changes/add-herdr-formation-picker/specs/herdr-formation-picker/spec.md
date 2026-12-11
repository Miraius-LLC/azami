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

- **WHEN** the caller invokes the picker from a Herdr pane
- **THEN** the picker opens in a Herdr popup with the pane's workspace context
- **AND** closing the popup restores focus to the underlying Herdr view

#### Scenario: Herdr is already showing a modal

- **WHEN** Herdr cannot open the picker because another modal is active
- **THEN** the action reports that the picker can be opened after the modal closes

### Requirement: Use the picker to start and manage a Run

The picker SHALL submit each confirmed draft as one
`establish-formation-run-lifecycle` command. It SHALL use the opaque binding revision
from the server projection for each target session being placed. A seating
change SHALL also carry the expected seating-plan revision. The server
SHALL apply the lifecycle's seating preconditions and commit the complete
draft atomically.

#### Scenario: Start a Run from a selected definition

- **WHEN** the caller selects a Formation definition, chooses panes for
  its Roles, and confirms the draft
- **THEN** the picker starts a Run with the selected seating and shows the
  result returned by the server

#### Scenario: Change the seating of a running Run

- **WHEN** the Operator or current coordinator Member opens a running Run in the picker
- **THEN** the picker shows its current seating as the starting draft
- **AND** the caller can confirm changes that add, remove, or move panes
  within the Run's Roles

#### Scenario: Move a seated session within the same Run

- **WHEN** the caller moves an already seated session whose Member has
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

- **WHEN** the response to a start or seating change is lost and the
  server's idempotency guarantee makes retry safe
- **THEN** a retry uses the same command ID, intent, and authenticated actor
- **AND** a committed command returns its saved result without creating
  another Run or applying another seating change

#### Scenario: A lost response cannot be retried safely

- **WHEN** a command may have been submitted and the client has no
  idempotency guarantee for the operation
- **THEN** the picker shows that the outcome is unknown and offers to
  inspect the Run without resending the command

#### Scenario: Open the picker without a definition

- **WHEN** the caller opens the start flow before choosing a Formation
  definition
- **THEN** the picker directs the caller to select a definition before
  editing or confirming seating

#### Scenario: The seating plan becomes stale during editing

- **WHEN** the server rejects the expected seating-plan revision after
  seating or an affected Member's open Assignments changed
- **THEN** the picker explains the conflict and asks the caller to
  review and confirm the refreshed draft
- **AND** the explanation omits the internal revision

#### Scenario: A pane observation changes before submission

- **WHEN** a target binding revision in a confirmed start or seating
  draft is stale
- **THEN** the server rejects the draft without applying it
- **AND** the picker refreshes the server view and asks the caller to
  review and confirm the new choices

#### Scenario: An unrelated pane observation changes

- **WHEN** an observation changes for a pane outside the confirmed draft
- **THEN** the unrelated update leaves the draft valid

### Requirement: Preserve Run actor authority

The server SHALL authorize Run operations under the lifecycle contract.
Only an authorized Operator may start the first Run of a Formation.
A current coordinator Member may start a follow-on Run of the same
Formation for the same Operator. Either actor may change seating or
end a Run they control. The server SHALL record the actual actor
separately from ownership. Local configuration locks SHALL constrain
the local user's picker and CLI actions.

#### Scenario: A coordinator Member starts a follow-on Run

- **WHEN** the current coordinator of an active Run starts another
  Run of the same Formation
- **THEN** the picker supplies the source Run to the lifecycle command
- **AND** the server preserves the owning Operator and records the
  coordinator Member as the actor

#### Scenario: The Operator confirms a seating change

- **WHEN** the Operator submits a permitted change using their own client
  credentials
- **THEN** the server records the Operator as the actor

#### Scenario: A coordinator Member confirms a seating change

- **WHEN** the coordinator submits a permitted change using a short-lived
  Member token issued after the local Worker verified its pane and session
- **THEN** the server records that Member as the actor

#### Scenario: The Worker's Member token is rejected

- **WHEN** the shared client reports a rejected Member token
- **THEN** the picker directs the caller back to the Worker to restore
  the verified session binding and refresh the Run state
- **AND** recovery submits no Run command and preserves the chosen actor

#### Scenario: A local lock disallows a picker action

- **WHEN** a local configuration lock disallows an action for the current user
- **THEN** the picker explains the restriction and submits no command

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

- **WHEN** the caller changes a pane's draft Role and presses Down
- **THEN** focus moves to another pane and the first pane's draft choice
  remains in the picker
- **AND** the Run changes only after the caller confirms the draft

#### Scenario: Cancel a seating draft

- **WHEN** the caller changes a Role selection and presses Esc
- **THEN** the popup closes and discards the unapplied draft
- **AND** the server's Run and seating stay unchanged

#### Scenario: Two panes select the same Role

- **WHEN** two pane rows in the seating draft select the same Role
- **THEN** the picker marks both rows and prevents submission
- **AND** an existing occupant remains selected until the caller
  explicitly changes that row

#### Scenario: Review changes before applying seating

- **WHEN** the draft removes a pane or moves it to another Role
- **THEN** the picker displays the affected panes and choices before
  Enter can submit the draft

### Requirement: Show choices, pane activity, and results

The picker SHALL show Herdr pane labels, current activity when
available, Role choices, and the result of a confirmed Run command.
It SHALL show shared agent and model values once and highlight
differences on the affected rows. It SHALL identify a Run by its
Formation name and start time. Internal pane and Run IDs, revisions,
storage locations, and account names SHALL remain hidden.

#### Scenario: Panes share an agent and differ in model

- **WHEN** all visible panes use the same agent and one uses a different model
- **THEN** the agent is shown once and the different model is shown on the
  affected row

#### Scenario: An observation is missing or stale

- **WHEN** observation continuity is lost or the host cannot supply activity
- **THEN** the picker marks retained observations with lost continuity as
  stale and shows unavailable where there is no observation to display
- **AND** the pane label and Role choice remain visible

#### Scenario: A pane becomes unavailable before application

- **WHEN** a selected pane becomes unavailable before the server applies the
  draft
- **THEN** the picker identifies the affected pane and offers a way to review
  the available panes before trying again

### Requirement: Read pane observations through the server client

The Worker provider SHALL obtain Herdr pane and agent observations using
the structured host APIs and publish them to the server. The server SHALL
provide the revisioned projection defined by `connect-workers-to-server`.
The picker SHALL read that projection through the shared client for
display and selection. Only a current pane-to-session binding with a
binding revision can supply a placement target. All native observation
I/O SHALL stay in the Worker provider.

#### Scenario: Pane activity changes while the picker is open

- **WHEN** the Worker publishes an updated pane observation to the server
- **THEN** the picker updates the pane's displayed activity from the
  server view
- **AND** after a read interruption the picker restores observation
  continuity through the server client

### Requirement: Confirm destructive Run actions separately

The initial picker SHALL limit seating confirmation to Run start and
seating changes. After v0.0.2, if the follow-up disband action is enabled, the plugin
SHALL expose it as a separate Herdr action with explicit confirmation,
the Formation name and Run start time, and the consequence of ending the
Run. The confirmation SHALL default to cancellation.

#### Scenario: Apply seating with Enter

- **WHEN** the caller presses Enter while editing seating
- **THEN** the picker submits the seating draft and leaves the Run active

#### Scenario: Disband a running Run

- **WHEN** the follow-up Herdr disband action is available after v0.0.2 and the caller invokes it for a selected Run
- **THEN** the popup shows the Formation name and Run start time with
  cancellation focused
- **AND** the Run ends only if the caller explicitly selects and confirms
  the disband action

### Requirement: Localize the picker in English and Japanese

The picker SHALL resolve its interface labels, help, confirmations, and
results through the shared localization defined by `add-localized-messages`.
English and Japanese SHALL both cover the picker flow. Formation Role names
and Herdr pane labels SHALL retain their supplied text.

#### Scenario: Open and confirm in Japanese

- **WHEN** the caller opens the picker in Japanese and applies a draft
- **THEN** the picker renders controls and the result in Japanese
- **AND** the Role names defined in the Formation are displayed unchanged

### Requirement: Keep picker presentation at the integration boundary

The picker renderer SHALL own its interface text and map its display
values to the shared public localization API. That API SHALL remain
independent of the Formation domain and the Herdr plugin.

#### Scenario: Render a Role and a Run command outcome

- **WHEN** the picker displays a Role and the outcome of a Run command
- **THEN** the renderer supplies the Role name and outcome values to the
  localization API
- **AND** the shared API requires only generic keys and values
