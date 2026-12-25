## MODIFIED Requirements

### Requirement: Seat a window before its first conversation

Team creation and Member addition SHALL require a currently verified
conversation for each new seat. The Server SHALL withhold a selectable
binding for a window that is waiting for its first conversation and
SHALL reject attempts to create a pending placement for it.

#### Scenario: Select a newly opened window

- **WHEN** a window is known but its conversation has not been verified
- **THEN** the inventory shows that it is waiting for a conversation
- **AND** no placement or welcome notice is recorded for an attempt to seat it
- **AND** a fresh selection can seat the window after its first conversation is verified
