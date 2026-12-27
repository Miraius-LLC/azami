## MODIFIED Requirements

### Requirement: Seat a window before its first conversation

A coordinator SHALL have a verified conversation. A Member may be
placed before its conversation is known when its Worker identifies an
agent at a current, unique window.
A window-only choice SHALL retain its reviewed window identity at
confirmation, including when a conversation begins during confirmation.

#### Scenario: Select a newly opened window

- **WHEN** the user confirms a Member window before its first conversation
- **THEN** the Team records the selected window as that Member's seat
- **AND** Team creation sends its notice only to the coordinator
- **AND** the Picker uses the same role controls and observed activity for the window

#### Scenario: Select a window from the Picker or CLI

- **WHEN** a person selects a Member's window in the Picker, including when adding to an existing Team
- **THEN** an eligible window without a conversation SHALL use the same list and controls as a window with a conversation
- **AND** `member add` and `team create --seat` SHALL accept a unique, explicitly named Member window without a conversation
- **AND** the coordinator SHALL use a verified conversation
- **AND** the CLI SHALL report that window as ready and count it when a window is omitted
- **AND** shell, unknown, and stale windows SHALL NOT qualify for window-only seating

#### Scenario: A conversation starts during confirmation

- **WHEN** a window-only choice gains a conversation before the seating write commits
- **THEN** the same verified window may still be seated and the existing attachment path binds its conversation
- **AND** a different window at the same address cannot take the selected seat

#### Scenario: Select a window by its alternate address

- **WHEN** an explicit seating selector matches a current address verified by the caller's Node
- **THEN** the selector SHALL resolve to the window's existing public identity and binding revision
- **AND** a selector that matches distinct windows SHALL be rejected as ambiguous
- **AND** an alternate address without a conversation SHALL require proof of the same live window
- **AND** public and alternate IDs SHALL match only on the caller's Node
- **AND** a window on another Node SHALL be selected by its unique name
