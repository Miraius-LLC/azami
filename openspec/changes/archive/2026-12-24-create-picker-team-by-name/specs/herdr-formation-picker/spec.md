## MODIFIED Requirements

### Requirement: Review and create a named Team

Picker SHALL support a name-only Team and an optional Formation TOML through
the existing enrolled Worker create path. It SHALL display eligible vacant
windows from the shared read and keep their exact binding revisions for submission.

#### Scenario: Review a name-only Team

- **WHEN** the user enters a valid Team name with no Formation file selected
- **THEN** Picker reviews the same single-Role Formation as name-only CLI creation, with the invoking eligible window as coordinator
- **AND** no create occurs until the user confirms the review

#### Scenario: Select a Formation file

- **WHEN** the user selects a valid Formation file with F
- **THEN** Picker reviews the Roles and seating of that Formation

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

- **WHEN** a selected local window or session differs at confirmation, or the shared create path rejects a changed placement
- **THEN** Picker explains the refusal and offers a refresh
- **AND** a local mismatch prevents submission before the Server call
- **AND** refreshing retains unchanged choices and requires another review before writing
