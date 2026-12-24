## MODIFIED Requirements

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
