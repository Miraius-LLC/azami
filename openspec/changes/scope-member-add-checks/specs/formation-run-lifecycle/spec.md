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

### Requirement: Use the display language when the Team language is unresolved

Team creation SHALL use the current display language for communication
when it cannot resolve the configured communication language.

#### Scenario: Creating a Team with an unreadable communication setting

- **WHEN** the caller and requested seats are authorized and the communication language cannot be resolved
- **THEN** Team creation succeeds with the current display language
