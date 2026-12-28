## ADDED Requirements

### Requirement: Restored foreground owner with helper processes

To restore a Herdr Claude seat in the background, the observer SHALL verify one foreground owner, its process generation, live conversation, and current window. It SHALL withhold proof if the owner is missing or duplicated, a job is stopped, or another Herdr foreground entry is named `claude` or `codex`.

Delivery SHALL separately verify the registered conversation and owning PID.

#### Scenario: The verified owner is accompanied by helpers

- **WHEN** the restored window's foreground group contains the qualified conversation owner and helper processes
- **THEN** the observer verifies the matching owner and permits the existing seat recovery path to continue

#### Scenario: The owner is ambiguous or has changed

- **WHEN** Herdr's foreground list contains an additional entry named `claude` or `codex`, omits the qualified PID, or duplicates it, or the generation, foreground state, or window fails its live check
- **THEN** the observer withholds the seat rebind evidence
