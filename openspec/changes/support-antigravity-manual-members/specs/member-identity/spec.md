## ADDED Requirements

### Requirement: Authorize manual Member work from an owned Antigravity session

Azami SHALL accept a macOS Antigravity Member only from a verified
Azami-owned foreground session established over ACP v1 stdio. Use the
session ID returned by the child connection and the shared current-launch
authorization for Task list and Result write. The standalone role guide
SHALL remain available without a verified seat.

#### Scenario: Complete a Task from Antigravity

- **GIVEN** the owned foreground client obtained its session ID before the first prompt and the coordinator selected its verified pane in the picker
- **WHEN** the Member lists Tasks and explicitly writes a Result
- **THEN** the coordinator can read the recorded Result and close the Task

#### Scenario: Standalone or disconnected Antigravity

- **WHEN** a caller selects a standalone Antigravity conversation or a lost or replaced launch
- **THEN** the old scope supplies no Task body and no authorized Result write
