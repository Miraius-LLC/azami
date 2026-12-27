## MODIFIED Requirements

### Requirement: Review and create a named Team

Picker SHALL support a name-only Team and an optional Formation TOML through
the existing enrolled Worker create path. It SHALL display eligible vacant
windows from the shared read and keep their exact binding revisions for submission.

#### Scenario: Review a name-only Team

- **WHEN** the user enters a valid Team name with no Formation file selected
- **THEN** Picker initially assigns the opening window as coordinator if eligible, and creates Member Roles for marked windows
- **AND** no create occurs until the user confirms the review

#### Scenario: Select a Formation file

- **WHEN** the user selects a valid Formation file with F
- **THEN** Space cycles through that Formation's Member Roles and the unselected state

#### Scenario: Confirm initial seating

- **WHEN** the user selects a valid Team name and initial seats with a verified local vacant window selected as coordinator
- **THEN** Picker shows each assignment on one line, using the window name and Role
- **AND** Picker adds a window ID only to distinguish duplicate names
- **AND** Enter on the complete review submits one atomic create through the shared path using the reviewed coordinator binding

#### Scenario: The window is too small for review

- **WHEN** the window is narrower than 40 columns or too short to show the complete seating review
- **THEN** Picker asks the user to enlarge the window and Enter sends no create

#### Scenario: Cancel or return to the draft

- **WHEN** the user goes back from review or closes the popup before confirmation
- **THEN** no create is submitted

#### Scenario: Binding changes before commit

- **WHEN** a selected local window or session differs at confirmation, or the shared create path rejects a changed placement
- **THEN** Picker explains the refusal and offers a refresh
- **AND** a local mismatch prevents submission before the Server call
- **AND** refreshing retains unchanged choices and requires another review before writing

#### Scenario: Another window changes while a seating review is confirmed

- **WHEN** Picker is verifying the reviewed local windows for creation or addition
- **THEN** events for windows outside that selection SHALL leave the confirmation eligible to proceed
- **AND** a lifecycle change to a selected window, a subscription gap, or a disconnect SHALL invalidate that verification


## ADDED Requirements

### Requirement: Picker creates a Team from a shell window

Picker SHALL list eligible windows on the enrolled Node even when the opening window has no agent conversation. The user SHALL be able to select a verified local vacant window as coordinator. Creation SHALL verify the reviewed bindings and direct the formation notice to the selected coordinator.

#### Scenario: Opening Picker from a shell

- **WHEN** the user opens Picker from a shell beside a verified local vacant agent window
- **THEN** the agent window is selectable as coordinator and the shell is identified as having no running agent
- **AND** confirming the draft creates the Team and sends the formation notice to the selected coordinator

#### Scenario: Creation completes while notice delivery is pending

- **WHEN** Picker receives a successfully created Team whose formation notice remains queued
- **THEN** Picker shows the Team name and where to check the notice's delivery
- **AND** a notice reported as undelivered remains distinct from one awaiting delivery

#### Scenario: A verified Member window has no conversation yet

- **WHEN** an eligible local Codex Member window has no verified conversation yet
- **THEN** Picker offers it using the same Member controls as a window with a conversation
- **AND** only an eligible window with a verified conversation can take the coordinator seat

#### Scenario: Herdr detects an agent after Picker opens

- **WHEN** a window has no agent observation when Picker opens and Herdr later detects an agent and publishes a verifiable conversation
- **THEN** Picker updates that row and makes it selectable without a refresh key
- **AND** a window that still has no agent remains unavailable, and unchanged Role choices and the focused window are preserved

#### Scenario: A conversation starts in the opening shell

- **WHEN** the opening shell gains a verified conversation while the Teams tab is open
- **THEN** Picker reloads the first page for the conversation without a refresh key or reopening
- **AND** when the read scope changes in either direction, Picker discards the previous Team rows, continuation cursor, and outstanding page request

#### Scenario: A window is remote or cannot be verified



- **WHEN** a window belongs to a different Node or lacks a verified seating binding
- **THEN** Picker does not allow that window to be assigned to an initial seat
