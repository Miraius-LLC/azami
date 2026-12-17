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

### Requirement: Inspect only authorized Teams

Teams SHALL list authorized active Teams by their authoritative names and
immutable IDs using the shared directory read. It SHALL fetch detail only for
the selected Team ID using the shared status read.
The TTY popup SHALL use the same configured Operator credential selection
as the terminal CLI.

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
- **THEN** it shows the keys configured for `azami.open`, or explains how to invoke the action and choose an unused binding when no key is configured
- **AND** it names the display language and explains how to save a missing Operator credential
- **AND** separate optional coexistence guidance describes `HERDR_AUTO_TITLE_PANES=false` without changing the environment or a pane label


### Requirement: Review and create a named Team

Picker SHALL use one Formation TOML and the existing enrolled Worker create
path. It SHALL display eligible vacant windows from the shared read and
keep their exact binding revisions for submission.

#### Scenario: Confirm initial seating

- **WHEN** the user selects a valid Team name and initial seats with the coordinator in the invoking agent window
- **THEN** Picker shows each assigned window and each unseated Role before any write
- **AND** C on the complete review submits one atomic create through the shared path

#### Scenario: The window is too small for review

- **WHEN** the window is narrower than 40 columns or too short to show the complete seating review
- **THEN** Picker asks the user to enlarge the window and C sends no create

#### Scenario: Cancel or return to the draft

- **WHEN** the user goes back from review or closes the popup before confirmation
- **THEN** no create is submitted

#### Scenario: Binding changes before commit

- **WHEN** the shared create path rejects a changed placement
- **THEN** Picker explains the refusal and offers a refresh
- **AND** refreshing retains unchanged choices and requires another review before writing

### Requirement: Show the result and next action

The popup SHALL show the committed Team name and ID, or explain what
prevented creation and what the user can do next in English and Japanese.

#### Scenario: Definite refusal

- **WHEN** the server rejects the confirmed input
- **THEN** Picker preserves the draft and explains a correction or refresh

#### Scenario: Unknown outcome

- **WHEN** the response does not establish whether the command committed
- **THEN** Picker displays the original immutable Team ID and offers a read-only lookup with the same Command ID and intent
- **AND** an inconclusive lookup preserves the unknown outcome during the open popup

#### Scenario: Offer the coordinator guide once

- **WHEN** creation is confirmed directly or by lookup in the open popup
- **THEN** Picker offers the localized guide once to the original coordinator pane if its captured session still matches
- **AND** the guide names the creating Worker and Team, and asks the coordinator to verify the seat with `azami member show` and read `azami skills show coordinator`
- **AND** the committed Team name and ID remain visible with a separate Herdr acceptance or unconfirmed prompt status
- **AND** an unconfirmed prompt tells the user to ask the agent in that pane to read the coordinator skill
- **AND** the popup never retries a prompt or sends one while creation is unconfirmed
