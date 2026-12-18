## ADDED Requirements

### Requirement: Verify shared workspace contracts on native Windows

The development workspace SHALL build with Windows MSVC and run the shared CLI, RPC, SQLite, and disposable PostgreSQL 19 contracts through the existing verification entry point. The Windows check SHALL use the same pinned strict OpenSpec validation, PostgreSQL target preflight, and PostgreSQL test-selection checks as supported hosts. Windows verification SHALL leave release distribution scoped to Linux and macOS.

#### Scenario: Check a candidate from a Windows verification seat

- **WHEN** the candidate's workspace check is run from a local Git checkout with the same SHA and history on native Windows with disposable PostgreSQL 19
- **THEN** the workspace builds, the CLI starts, and the regular and PostgreSQL checks exercise the shared contracts
- **AND** the record identifies the MSVC host and target, shows native execution of the built executable, and records the path, child process, and file assertions

#### Scenario: Keep platform-specific assertions

- **WHEN** a test includes both a shared contract and a native boundary that Windows does not implement
- **THEN** the shared assertions still run on Windows and the native assertions still run on their supported platforms
- **AND** the review evidence compares the same-profile Nextest inventories by binary ID and test name, maps moved cases, and explains native-only omissions
