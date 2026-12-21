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

#### Scenario: Terminal input disconnects

- **WHEN** the popup loses terminal input
- **THEN** the popup exits
- **AND** any review that was not confirmed makes no changes

#### Scenario: Herdr is already showing a modal

- **WHEN** Herdr refuses to open the popup because another modal is active
- **THEN** the launcher explains the refusal and asks the user to close the modal before trying again

### Requirement: Show windows in the invoking location

Picker SHALL default to the invoking Herdr workspace and Git repository.
The plugin SHALL use the Git common directory so linked worktrees count as
one repository. Picker SHALL group the local windows by Herdr tab name in
tab order and display one row per window, without row numbers or IDs.
Each row SHALL display idle, working, blocked, or unknown with both text and
color. The local inventory SHALL convey no seating authority.

#### Scenario: Other locations have windows

- **WHEN** another repository or workspace has windows
- **THEN** the default view excludes those windows
- **AND** L cycles through this location, other local locations, and authorized candidates on other machines
- **AND** only matching Server bindings can be used in seating confirmation

#### Scenario: Location or activity is unknown

- **WHEN** the invoking repository cannot be verified or the host omits an activity
- **THEN** the default view does not include unverified peers and the affected rows show unknown activity where appropriate

#### Scenario: Window inventory or eligibility cannot be verified

- **WHEN** Picker opens or refreshes its local candidate list
- **THEN** it reads window details and session evidence together from the enrolled Worker's Herdr connection and permits selection only when the observed session matches the Server binding
- **AND** a changed session disables the affected row and offers a refresh
- **AND** refresh keeps cancellation responsive and bounds the total time spent verifying repositories
- **AND** an unavailable Herdr list, an unverified repository, and an unavailable Worker are reported separately from an empty candidate list
- **AND** switching away from Picker cancels its in-progress list read

#### Scenario: Herdr has not published native Claude's session

- **WHEN** Herdr omits the session but native Claude verification establishes the live session for that window
- **THEN** Picker uses that verified session to match the Server binding for both the invoking window and local candidates

#### Scenario: Open from a seated window

- **WHEN** the invoking session has a Server-verified seat
- **THEN** Picker shows the session's own Team name and Role using the existing seat discovery read
- **AND** opening or refreshing the view does not change seating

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

#### Scenario: The Formation path is not a regular file

- **WHEN** the Formation path points to a non-regular file
- **THEN** Picker reports the existing file-read failure without waiting for input from that file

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

### Requirement: Use the recorded Team language in Formation notices

Team creation SHALL record `language.communication`, or the caller's display
language when unset, in the existing Run-start tag. Notices and previews SHALL
use that tag. Picker controls SHALL use the current display language.

#### Scenario: The language tag is absent or unsupported

- **WHEN** a Team predates language recording
- **THEN** its notices use the acting client's display language
- **AND** a tag with no catalog uses English

#### Scenario: Add seats from a different display language

- **WHEN** a coordinator using an English Picker adds seats to a Team with a Japanese communication tag
- **THEN** the preview and Coordinator's Message use Japanese while the Picker controls remain in English
- **AND** each newly seated Member with a verified conversation receives one Japanese welcome Message
- **AND** repeating the same seating command does not record another Message

#### Scenario: A seat has no verified conversation

- **WHEN** a newly seated Member has no verified conversation
- **THEN** the seating transaction registers no welcome Message for that seat
- **AND** a capable Worker's verified fresh Codex window receives the same localized welcome as its initial input, once for the newly committed placement
- **AND** attaching the later conversation does not create a second welcome

#### Scenario: Render a Member welcome for terminal input

- **WHEN** a Team, Role, or coordinator label is blank or contains shell metacharacters, control characters, or whitespace other than a plain space
- **THEN** the Member welcome omits that label and its clause, using the generic welcome if the Team label is omitted
- **AND** safe labels, including Japanese text and underscores, retain their spelling in both delivery routes
- **AND** the welcome starts with `azami: ` and uses one line without shell metacharacters or contractions

#### Scenario: Coordinator adds a seat from the CLI

- **WHEN** the coordinator uses the CLI to add a seat
- **THEN** the newly seated Member receives a welcome when its conversation is verified
- **AND** the coordinator sees the CLI result without receiving another copy

### Requirement: Review and close the current Team

The Picker SHALL let the current Coordinator review closing their Team. It SHALL
use authoritative Task and seating information and refuse confirmation when it
cannot read a complete list of unfinished Tasks. It SHALL explain how to resolve
unfinished Tasks, including Tasks with a Report still awaiting closure. Closing
the Team keeps the windows and conversations open.

#### Scenario: Confirm a Team close

- **WHEN** the Coordinator confirms closure of a Team without unfinished work
- **THEN** the Server records a localized one-line notice for each current seat using existing Messages
- **AND** it waits at most five seconds for pane handoff before attempting Close under the existing writer checks
- **AND** it reports the seats for which handoff was unconfirmed without preventing closure

#### Scenario: An assignment arrives while the notices are being delivered

- **WHEN** the final Close refuses after the original notices were recorded
- **THEN** the Team remains active and the Server records one localized cancellation notice for the same seats
- **AND** repeating the same confirmation does not record duplicate notices or closure

#### Scenario: Seating changes before a Picker confirmation

- **WHEN** the seating revision captured in the confirmation differs from the writer's current revision
- **THEN** the Server refuses before recording any notices
- **AND** the Picker requests a fresh review of the current seats

#### Scenario: Seating changes while the notices are being delivered

- **WHEN** a Member is seated, unseated, or placed again before the Close writer runs
- **THEN** Close refuses and the Picker requests a fresh review of the current seats
- **AND** the Server withdraws the advance notices that could still be offered
- **AND** it corrects notices with confirmed or possible handoff at the original placements
- **AND** the result lists the original Roles whose corrections are unconfirmed, including departed or replaced seats
- **AND** after withdrawal commits, the Server waits for correction handoff only within the original five-second budget

#### Scenario: A closure has no fresh notice result

- **WHEN** the Client reconciles the original committed Command ID or uses a Server without closure notices
- **THEN** the result distinguishes the unavailable per-seat outcomes from a Server that sent no notices
- **AND** the Client still reports the successful Close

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

#### Scenario: Register one guide when creating a Team

- **WHEN** an enrolled picker Worker commits a Team with its original opening session seated as coordinator
- **THEN** the create command registers one native guide Delivery addressed to that exact seat binding if the current Worker generation supports guides and notice capacity is available
- **AND** the localized guide identifies the Team by its validated ID, attributes creation to an enrolled Worker, and points to `azami skills show coordinator`
- **AND** repeating the create command or reading its committed result does not register another guide

#### Scenario: The coordinator session changes before input

- **WHEN** the committed coordinator pane disappears or presents a different session before input
- **THEN** the native delivery path sends no guide to that pane
- **AND** the guide is never moved to a replacement seat or sent through Herdr prompt

#### Scenario: The guide is unavailable

- **WHEN** Team creation commits and the guide could not be registered or handed off
- **THEN** the popup still shows the committed Team and directs the user to ask the coordinator to read the skill if the guide does not appear

#### Scenario: Server and Worker builds differ during replacement

- **WHEN** the Worker generation has not advertised support for coordinator guides
- **THEN** the Server registers no guide or pending notice for that create and continues ordinary Delivery on that connection
- **AND** the popup shows the skill command as a manual fallback

#### Scenario: An earlier Server handles a Picker create

- **WHEN** a new Picker submits a create to a Server that supports enrolled Team creation and predates coordinator guides
- **THEN** the Server commits the Team through the existing create route
- **AND** the popup shows the committed Team and the manual skill command

#### Scenario: An incompatible offer arrives on a negotiated stream

- **WHEN** a Worker receives a malformed or unsupported Delivery offer
- **THEN** the Worker refuses that offer before it requests input admission
- **AND** it continues receiving on the same stream

#### Scenario: A pending guide outlives a supporting Worker generation

- **WHEN** a guide is pending and the same Node reconnects without guide support
- **THEN** the Server leaves the ordinary Message notice capacity available and skips the guide on that stream
- **AND** the guide remains subject to its separate limit and original deadline

### Requirement: Inspect and extend a seated Team

Picker SHALL show the invoking Team's authorized seat roster and join it
to local windows by Node and pane identity. A seated coordinator SHALL
select vacant windows with Space, choose Roles, and explicitly confirm
the complete addition. Picker SHALL submit the existing add-only
seating command using the selected binding revisions and its original
Command ID until the outcome is known.

#### Scenario: Open from a regular Member

- **WHEN** the invoking window belongs to a Member without seating authority
- **THEN** Picker shows only the Team information available to that Member
- **AND** it never submits an addition using separately saved Operator credentials

#### Scenario: The response is lost after confirmation

- **WHEN** transport fails after the addition may have committed
- **THEN** Picker reconciles the original Command ID and does not create another addition

### Requirement: Deliver formation context to the recorded seats

The seating writer SHALL accept one Message per occupied seat in the
seating transaction. The current renderer SHALL supply only the
coordinator's Message. Picker SHALL preview its format. Delivery failure
SHALL leave seating committed.

#### Scenario: The Formation path is not a regular file

- **WHEN** the Formation path points to a non-regular file
- **THEN** Picker reports the existing file-read failure without waiting for input from that file

#### Scenario: Confirm initial seating

- **WHEN** initial seating is confirmed
- **THEN** one coordinator Message contains the recorded roster, Roles, window names and activity when available, and the first coordinator commands

#### Scenario: Review and confirm an addition

- **WHEN** the coordinator confirms a seating review with two additions
- **THEN** the coordinator receives one Message describing both committed seats
- **AND** replay of that command does not enqueue another Message

#### Scenario: The coordinator cannot receive the Message

- **WHEN** a seating command succeeds but its Message cannot be delivered
- **THEN** Picker reports the failed or unconfirmed notification separately from the successful seating


#### Scenario: Add seats through the CLI

- **WHEN** an Operator adds seats through `azami member add --operator`
- **THEN** the coordinator receives one Message with the committed additions
- **AND** when the seated coordinator issues `azami member add` directly, the CLI reports the additions and the Server queues no duplicate Message

### Requirement: Present a compact, readable Picker

The popup SHALL present the locally selected language in a three-row
header with the Azami mark, active tab and available connection information.
It SHALL group windows and the current Team in separate panels, align columns
by terminal cells, and reserve the last row for the current screen's keys.
The Teams, Settings and Close views SHALL use the same panel and footer
layout. Settings SHALL remain read-only.

#### Scenario: Display the full header and settings

- **WHEN** the popup has room for the full mark
- **THEN** the wordmark and version, context, and tabs start in the same column beside the mark
- **AND** panel borders are subdued and colored badges have side padding and distinguish adjacent rows
- **AND** Settings shows the configured launch key and the command for inspecting effective settings

#### Scenario: A compact or colorless terminal

- **WHEN** the terminal has 80 columns or color is disabled
- **THEN** pane labels may be shortened to retain aligned activity and Role columns
- **AND** the active tab, cursor, planned seats and activity remain distinguishable by text or symbols
- **AND** the footer starts with tab navigation, shows available window navigation, selection, Role, review, closure, place and refresh keys in order, and ends with the exit or back key
- **AND** the Close confirmation key is absent when the existing closure checks do not allow it

#### Scenario: Windows arrive before the current Team

- **WHEN** the local window list is available while the current Team is still being read
- **THEN** the Picker displays the windows immediately and updates their roles as the Team becomes available
- **AND** the roles that still need a Team read are shown as loading
- **AND** the early window list does not authorize a seating change

#### Scenario: Give spare window rows to the current Team

- **WHEN** the current Team and the local windows have finished loading
- **THEN** the Picker gives unused window rows to the Team panel
- **AND** when the lists overflow, the focused window remains visible and the Team panel shows how many seated Members it omits
- **AND** an in-progress read retains the panel split until the read finishes

#### Scenario: Refresh reaches its deadline with partial information

- **WHEN** some observations or Team details have arrived and another read reaches the deadline
- **THEN** the Picker shows the information it read and tells the user to press R to refresh
- **AND** a role that depends on an unfinished Team read is shown as unread

#### Scenario: Display window evidence

- **WHEN** the existing observation identifies an agent, activity or machine label
- **THEN** the Picker may display that evidence with text and color
- **AND** missing observations remain unknown without an additional query

#### Scenario: Navigate with the footer shortcuts

- **WHEN** focus is outside a text field
- **THEN** Left and Right switch tabs in the same directions as Shift+Tab and Tab
- **AND** Q acts as Escape, including returning from an unsubmitted confirmation
- **AND** E advances the Role and Shift+E selects the previous Role in both creation and addition

#### Scenario: Enter text without switching screens

- **WHEN** the user edits a Team name, definition path or new Role
- **THEN** typing q enters that character and Left and Right do not switch tabs

#### Scenario: Read the footer at 100 columns

- **WHEN** the user opens a Picker screen at 100 columns in English or Japanese
- **THEN** all applicable primary shortcuts fit on the bottom row
- **AND** each key is bold, followed by one space and its description, with three spaces between hints
