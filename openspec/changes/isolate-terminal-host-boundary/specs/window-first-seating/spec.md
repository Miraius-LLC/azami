## MODIFIED Requirements

### Requirement: Seat a window before its first conversation

A coordinator SHALL have a verified conversation. A Member may be
placed at a current, unique window before its conversation is known.
A window-only choice SHALL retain its reviewed window identity at
confirmation, including when a conversation begins during confirmation.

#### Scenario: Select a newly opened window

- **WHEN** the user confirms a Member window before its first conversation
- **THEN** the Team records the selected window as that Member's seat
- **AND** Team creation sends its notice only to the coordinator
- **AND** the Picker uses the same role controls and observed activity for the window

#### Scenario: A conversation starts during confirmation

- **WHEN** a window-only choice gains a conversation before the seating write commits
- **THEN** the same verified window may still be seated and the existing attachment path binds its conversation
- **AND** a different window at the same address cannot take the selected seat
