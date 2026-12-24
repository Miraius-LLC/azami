## ADDED Requirements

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
