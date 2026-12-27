## ADDED Requirements

### Requirement: Picker creates a Team from a shell window

Picker SHALL list eligible windows on the enrolled Node even when the opening window has no agent conversation. The user SHALL be able to select a verified local vacant window as coordinator. Creation SHALL verify the reviewed bindings and direct the formation notice to the selected coordinator.

#### Scenario: Opening Picker from a shell

- **WHEN** the user opens Picker from a shell beside a verified local vacant agent window
- **THEN** the agent window is selectable as coordinator and the shell is identified as having no running agent
- **AND** confirming the draft creates the Team and sends the formation notice to the selected coordinator

#### Scenario: An agent has no conversation yet

- **WHEN** a local agent is running without a conversation
- **THEN** its window is not selectable and Picker explains that sending the first input makes it eligible once verified

#### Scenario: A window is remote or cannot be verified

- **WHEN** a window belongs to a different Node or lacks a verified seating binding
- **THEN** Picker does not allow that window to be assigned to an initial seat
