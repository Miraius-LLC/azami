## MODIFIED Requirements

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
- **THEN** Picker reconciles the original Command ID against the confirmed targets, including after a window is renamed
- **AND** the same Command ID with different Role-to-window assignments is rejected

#### Scenario: Add distinct windows with the same label

- **WHEN** the coordinator selects windows whose display labels match
- **THEN** distinct Node and pane identities can be confirmed, and the review shows those identities beside the labels
- **AND** both the window list and the review show the same row reference at the minimum review width
- **AND** a repeated target cannot be confirmed
