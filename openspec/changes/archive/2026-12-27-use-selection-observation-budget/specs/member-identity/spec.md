## ADDED Requirements

### Requirement: Use the lookup budget for one selected window
When verifying one selected window, Azami SHALL allow native conversation evidence to complete within the remaining lookup deadline. The regular inventory SHALL retain its per-window budgets.

#### Scenario: The selected caller responds after an inventory pane allowance
- **WHEN** the one selected window produces fresh evidence before the lookup deadline
- **THEN** Azami may use the existing Member seat only if the physical window and conversation still match

#### Scenario: The selected conversation has changed
- **WHEN** a live lookup discovers a different conversation from the adopted seat
- **THEN** Azami refuses the old seat before executing the command
