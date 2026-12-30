## ADDED Requirements

### Requirement: Keep an unavailable terminal inventory unconfirmed

A terminal inventory timeout SHALL withhold input and seating evidence for unverified windows. Existing verified conversation continuity MAY remain available within its existing limit. A timeout MUST NOT establish window loss.

#### Scenario: An inventory reply misses its deadline

- **WHEN** the terminal adapter times out while reading the layout
- **THEN** unverified windows remain unavailable for input and new seating
- **AND** the partial view does not produce window-loss notices
- **AND** Member status reports the missing conversation evidence as `not_observed`; `session_mismatch` means two known conversations differ

#### Scenario: The next successful inventory confirms or restores the window

- **WHEN** a complete terminal inventory arrives on the same observation subscription
- **THEN** a seated window still absent qualifies for the existing confirmation and notice checks
- **AND** a matching input-ready window can resume ordinary delivery recovery
