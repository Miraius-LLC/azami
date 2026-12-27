# member-identity Specification

## Purpose

Describe safe diagnostic guidance for verification of the current Member seat.

## Requirements

### Requirement: Guide a missing Member observation

When the CLI cannot find a verifiable pane and agent session in the
selected observation, it SHALL explain how to compare the Worker socket
with the intended Herdr session. A missing observation alone SHALL NOT
be reported as proof of a different Herdr session.

#### Scenario: Member observation is missing

- **WHEN** Member verification reports a missing observation
- **THEN** the localized diagnostic directs the user to compare the socket shown by `azami worker status` with the intended Herdr session
- **AND** the getting-started guide explains how to proceed if the sockets differ or match

### Requirement: Use the lookup budget for one selected window
When verifying one selected window, Azami SHALL allow native conversation evidence to complete within the remaining lookup deadline. The regular inventory SHALL retain its per-window budgets.

#### Scenario: The selected caller responds after an inventory pane allowance
- **WHEN** the one selected window produces fresh evidence before the lookup deadline
- **THEN** Azami may use the existing Member seat only if the physical window and conversation still match

#### Scenario: The selected conversation has changed
- **WHEN** a live lookup discovers a different conversation from the adopted seat
- **THEN** Azami refuses the old seat before executing the command
