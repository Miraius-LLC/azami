## ADDED Requirements

### Requirement: Confirm a Member addition against its selected seats

For an add-only seating command, the Server SHALL check current authority,
Role availability, and the selected window bindings at the write boundary.
A change elsewhere in the Team's seating revision SHALL allow the addition
when all of those checks pass. Seating commands that remove or move a Member
SHALL continue to require the reviewed seating revision.

#### Scenario: Two requests use the same seating revision

- **WHEN** two authorized add-only requests choose different vacant or new Roles and different eligible windows
- **THEN** both additions can commit from the same reviewed revision
- **AND** if the requests instead choose the same Role or window, the conflicting addition is refused

#### Scenario: The selected window still holds another Member's seat

- **WHEN** a new addition selects a current Node, pane, and window ID held by another Member of the Team
- **THEN** the Server refuses the addition whether the reviewed revision is current or stale
- **AND** the CLI and Picker identify the current Member and explain how to move the seat with its Tasks, or finish its Tasks and vacate a non-coordinator seat

#### Scenario: Moving a Member to a different Role in the same conversation

- **WHEN** a Role move preserves the Member's binding
- **THEN** the same writer records the unique window observed for that binding when available
- **AND** when the window ID is absent or ambiguous, the placement remains without a window ID until delivery can verify a unique observation

#### Scenario: The same seating plan vacates a conflicting seat

- **WHEN** a validated plan removes a seat and adds a new Member to the window it frees
- **THEN** that departing seat does not prevent the addition

#### Scenario: A pane ID was reused for a different window

- **WHEN** the selected pane now has a different window ID from the prior Member's seat
- **THEN** that seat does not block the addition to the new window

### Requirement: Use the display language when the Team language is unresolved

Team creation SHALL use the current display language for communication
when it cannot resolve the configured communication language.

#### Scenario: Creating a Team with an unreadable communication setting

- **WHEN** the caller and requested seats are authorized and the communication language cannot be resolved
- **THEN** Team creation succeeds with the current display language

#### Scenario: Creating a Team with an invalid communication tag

- **WHEN** the CLI or Picker resolves a configured communication tag that StartRun would reject
- **THEN** the client uses the display language for both the saved language and the creation notice
