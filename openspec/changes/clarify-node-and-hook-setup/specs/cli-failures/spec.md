## ADDED Requirements

### Requirement: Preserve the registered Server when reusing enrollment

The CLI SHALL check the existing registration before contacting a Server with a reused Worker credential or changing the saved registration.

#### Scenario: A valid credential exists for a different Server

- **WHEN** the user requests `node add` for another Server and a usable Worker credential for it is already saved
- **THEN** the CLI retains the current registration, does not contact the requested Server, and tells the user to run `azami node delete` before switching Servers

### Requirement: Report unsupported receipt hook installation

Windows setup SHALL report receipt hooks as unavailable and continue installing supported components. The direct hook installer SHALL refuse on Windows. Hook removal SHALL remain available.

#### Scenario: Set up a supported agent on Windows

- **WHEN** the user runs setup with a detected Claude Code or Codex installation on Windows
- **THEN** the CLI explains that receipt hooks are unavailable on Windows and does not change hook settings

#### Scenario: Manage an existing hook on Windows

- **WHEN** the user tries to install receipt hooks directly on Windows
- **THEN** the CLI refuses installation and leaves the settings unchanged
- **AND** the user can still uninstall existing hooks
