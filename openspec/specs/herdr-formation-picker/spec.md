# herdr-formation-picker Specification

## Purpose

Create a named Team with its initial seating and inspect authorized Team and
setup information from a single Herdr popup.

## Requirements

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

### Requirement: Show windows in the invoking location

Picker SHALL default to the invoking Herdr workspace and Git repository.
The plugin SHALL use the Git common directory so linked worktrees count as
one repository. Picker SHALL group the local windows by Herdr tab name in
tab order and display one row per window, without row numbers or IDs.
Each row SHALL display idle, working, completed, blocked, or unknown with both text and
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

#### Scenario: Herdr reports a completed turn

- **WHEN** Herdr reports the window's activity as done
- **THEN** Picker shows the turn as completed and distinguishes it from idle and unknown activity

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
- **AND** it shows the display language and its settings source
- **AND** separate optional coexistence guidance describes `HERDR_AUTO_TITLE_PANES=false` without changing the environment or a pane label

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

#### Scenario: Another window changes while a seating review is confirmed

- **WHEN** Picker is verifying the reviewed local windows for creation or addition
- **THEN** events for windows outside that selection SHALL leave the confirmation eligible to proceed
- **AND** a lifecycle change to a selected window, a subscription gap, or a disconnect SHALL invalidate that verification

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

Picker SHALL use the Server's close readiness and the reviewed seating revision.
It SHALL mark missing Task descriptions as unavailable and identify how to
resolve unfinished Tasks. Closing the Team leaves its windows open.

#### Scenario: Review with missing Task descriptions

- **WHEN** a Task description is unavailable in the review
- **THEN** Picker marks the description as unavailable and follows the Server's close readiness
- **AND** a refusal includes its reason and the CLI command for the same Team and authority

#### Scenario: Confirm a Team close

- **WHEN** the coordinator confirms and the Server accepts the reviewed closure
- **THEN** the Server commits closure and its notices together under the Team close notice contract
- **AND** the Picker reports the committed closure independently of notice receipt

#### Scenario: The review becomes stale

- **WHEN** the seating revision no longer matches or unfinished work blocks closure
- **THEN** the Server records no closure notices and the Picker explains the refusal
- **AND** a stale seating revision requires a fresh review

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
- **THEN** the create command registers one native guide Delivery addressed to that exact seat binding if the current Worker generation supports native recovery and notice capacity is available
- **AND** the localized guide identifies the Team by its validated ID, attributes creation to an enrolled Worker, and points to `azami skills read coordinator`
- **AND** repeating the create command or reading its committed result does not register another guide

#### Scenario: The coordinator session changes before input

- **WHEN** the committed coordinator pane disappears or presents a different session before input
- **THEN** the native delivery path sends no guide to that pane
- **AND** the guide is never moved to a replacement seat or sent through Herdr prompt

#### Scenario: The guide is unavailable

- **WHEN** Team creation commits and the guide could not be registered or handed off
- **THEN** the popup still shows the committed Team and directs the user to ask the coordinator to read the skill if the guide does not appear

#### Scenario: An incompatible offer arrives on a negotiated stream

- **WHEN** a Worker receives a malformed or unsupported Delivery offer
- **THEN** the Worker refuses that offer before it requests input admission
- **AND** it continues receiving on the same stream

#### Scenario: Pending guides leave ordinary Message notice capacity available

- **WHEN** a guide is pending and one ordinary Message notice slot remains
- **THEN** an eligible ordinary Message can use the remaining slot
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
- **AND** the Picker offers no write authority beyond that verified seat

#### Scenario: The response is lost after confirmation

- **WHEN** transport fails after the addition may have committed
- **THEN** Picker reconciles the original Command ID against the confirmed targets, including after a window is renamed
- **AND** the same Command ID with different Role-to-window assignments is rejected

#### Scenario: Add distinct windows with the same label

- **WHEN** the coordinator selects windows whose display labels match
- **THEN** distinct Node and pane identities can be confirmed, and the review shows those identities beside the labels
- **AND** both the window list and the review show the same row reference at the minimum review width
- **AND** a repeated target cannot be confirmed

### Requirement: Deliver formation context to the recorded seats

The seating writer SHALL accept one Message per occupied seat in the
seating transaction. The current renderer SHALL supply only the
coordinator's Message. Picker SHALL preview its format. Delivery failure
SHALL leave seating committed.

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

### Requirement: Preserve the label of a verified Windows pane

Azami SHALL report the current Herdr label of a verified Windows owned pane in
the same window observation used for seating. A label SHALL supply no authority
of its own.

#### Scenario: Seat a Windows pane by label

- **GIVEN** a verified owned Windows pane has a unique label
- **WHEN** the Worker observes the label from its authenticated terminal
- **THEN** the pane list shows that label and the existing initial seating command can select that pane by label

#### Scenario: Rename or clear a live pane label

- **WHEN** an authenticated terminal reports a changed or cleared label for a still-verified Windows pane
- **THEN** the Worker updates the observed label for that same pane

### Requirement: Reconcile a Claude window with a registered custom socket

When the default Claude Code socket is absent, the Worker SHALL use a socket
named in the foreground process registration as evidence only after verifying
its local owner and peer and rechecking the foreground process generation and
conversation. Picker SHALL show one row when that evidence matches the ordinary
terminal observation of the same window. It SHALL keep its established address
when one has already been selected.

#### Scenario: One Claude Code window appears through both sources

- **GIVEN** a Claude Code process in a Herdr pane listens on the socket named in its current registration outside the default socket directory
- **WHEN** the Worker verifies the same live foreground process and conversation through the Herdr pane and ordinary terminal
- **THEN** Picker shows one candidate for that window at its established address if present

#### Scenario: The registered socket cannot prove the foreground session

- **WHEN** the socket is absent, its peer does not match, or the foreground process or conversation changes during verification
- **THEN** the Worker does not use that socket as evidence to merge rows or authorize that session
- **AND** any independently verified candidate remains available under the existing selection rules
