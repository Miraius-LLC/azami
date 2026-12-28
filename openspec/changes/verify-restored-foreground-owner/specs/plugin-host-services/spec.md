## ADDED Requirements

### Requirement: Restored foreground owner with helper processes

During background verification of a restored Herdr window, the observer SHALL use live qualification to identify one foreground conversation owner in the presence of helper processes. It SHALL require a matching process generation, live conversation, and current window before allowing the seat to follow. A competing foreground agent, missing owner, duplicate owner, or stopped job SHALL prevent verification.

#### Scenario: The verified owner is accompanied by helpers

- **WHEN** the restored window's foreground group contains the qualified conversation owner and helper processes
- **THEN** the observer verifies the matching owner and permits the existing seat recovery path to continue

#### Scenario: The owner is ambiguous or has changed

- **WHEN** the foreground list contains another agent, omits the qualified PID, or duplicates it, or the generation, foreground state, or window fails its live check
- **THEN** the observer withholds the seat rebind evidence
