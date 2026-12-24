## ADDED Requirements

### Requirement: Preserve the registered Server when reusing enrollment

The CLI SHALL check the existing registration before contacting a Server with a reused Worker credential or changing the saved registration.

#### Scenario: A Node is already registered with a different Server

- **WHEN** the user requests `node add` for another Server without an enrollment for it that may already have completed
- **THEN** before requesting a terminal or contacting the Server, the CLI retains the current registration and gives `azami node delete` followed by `azami node add` for the requested Server
- **AND** it identifies any conflicting configuration file and environment variable to update or clear

#### Scenario: The user deletes the local registration

- **WHEN** the user runs `azami node delete` successfully
- **THEN** the CLI explains how to register a Server of the user's choice and leaves existing URL settings untouched

### Requirement: Report unsupported receipt hook installation

Windows setup SHALL report receipt hooks as unavailable and continue installing supported components. The direct hook installer SHALL refuse on Windows. Hook removal SHALL remain available.

#### Scenario: Set up a supported agent on Windows

- **WHEN** the user runs setup with a detected Claude Code or Codex installation on Windows
- **THEN** the CLI explains that receipt hooks are unavailable on Windows and does not change hook settings

#### Scenario: Manage an existing hook on Windows

- **WHEN** the user tries to install receipt hooks directly on Windows
- **THEN** the CLI refuses installation and leaves the settings unchanged
- **AND** the user can still uninstall existing hooks
