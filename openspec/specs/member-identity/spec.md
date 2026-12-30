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
- **THEN** the localized diagnostic directs the user to compare the socket shown by `azami node show` with the intended Herdr session
- **AND** the getting-started guide explains how to proceed if the sockets differ or match

### Requirement: Use the lookup budget for one selected window
When verifying one selected window, Azami SHALL allow native conversation evidence to complete within the remaining lookup deadline. The regular inventory SHALL retain its per-window budgets.

#### Scenario: The selected caller responds after an inventory pane allowance
- **WHEN** the one selected window produces fresh evidence before the lookup deadline
- **THEN** Azami may use the existing Member seat only if the physical window and conversation still match

#### Scenario: The selected conversation has changed
- **WHEN** a live lookup discovers a different conversation from the adopted seat
- **THEN** Azami refuses the old seat before executing the command

### Requirement: Explain stock Claude seat recovery in v0.0.3

The user guide SHALL explain how to inspect the current seat, review outstanding Tasks and recover a changed stock Claude Code seat under the existing authority rules.

#### Scenario: A conversation changes in the same pane

- **WHEN** a user switches conversations with clear or resume
- **THEN** the guide directs them to check the intended seat and points to the authorized Member and coordinator recovery commands

### Requirement: Distinguish missing identity evidence from a changed identity

The Server SHALL return a temporary observation refusal if an owned Member's identity cannot be checked due to a gap in observations. A confirmed identity mismatch SHALL remain an authority refusal. The Picker SHALL display a missing local conversation as unverified even if the Server has a known conversation for the same window.

#### Scenario: Owned Member observation has a continuity gap

- **WHEN** a Member request or final write check cannot verify the owned window due to an observation gap
- **THEN** the Server returns an unavailable error without granting authority based on old evidence

#### Scenario: Local conversation is unverified

- **WHEN** the Picker cannot verify the local conversation for a window with a known Server binding
- **THEN** it displays the session as unverified and disallows seating with that binding
