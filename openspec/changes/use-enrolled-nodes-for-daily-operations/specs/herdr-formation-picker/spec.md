## MODIFIED Requirements

### Requirement: Inspect only authorized Teams

Teams SHALL list authorized active Teams by their authoritative names and
immutable IDs using the shared directory read. It SHALL fetch detail only
for the selected Team ID using the shared status read. The TTY popup SHALL
use the same seat and enrolled Node authority as the terminal CLI.

#### Scenario: Browse Teams from a seated or unseated window

- **GIVEN** active Teams are visible to a seated coordinator, including a Team started on a different Node
- **WHEN** the coordinator opens the Teams tab from that seat
- **THEN** the directory matches `azami team list` from the same window
- **AND** a verified unseated window uses the same enrolled Node directory as `azami team list`

#### Scenario: Browse Teams from a Member seat

- **WHEN** the shared directory refuses coordinator access for a verified Member seat
- **THEN** the Picker shows only the Teams identified by that window's verified seats in the preparation
- **AND** opening a Team's detail still requires the shared status authorization

#### Scenario: Inspect a selected Team

- **WHEN** a caller selects a Team in an authorized directory page
- **THEN** the detail shows the permitted state, Roles, Members and vacancies available from the status read
- **AND** selection and refresh do not modify a Team
- **AND** when the current seat cannot read the selected Team's status, the detail reports that access limit without displaying placeholder Member activity

#### Scenario: Distinguish empty and unavailable data

- **WHEN** the directory or detail is empty, refused, fails to load, or contains unavailable observations
- **THEN** Teams renders the distinct outcome without broadening access or interpreting absent observations as stopped work

### Requirement: Inspect public settings and setup guidance

Settings SHALL display the effective public endpoint, language, authority
mode, and settings sources or correction locations. It SHALL perform no
writes to local configuration or Herdr.

#### Scenario: Set up a launch binding and coexist with Auto Title

- **WHEN** the user reads setup guidance
- **THEN** it shows the keys configured for `azami.open`, or explains how to invoke the action and choose an unused binding when no key is configured
- **AND** it names the display language and explains missing Node registration
- **AND** separate optional coexistence guidance describes `HERDR_AUTO_TITLE_PANES=false` without changing the environment or a pane label
