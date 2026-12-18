## ADDED Requirements

### Requirement: Verify shared workspace contracts on native Windows

The development workspace SHALL build with Windows MSVC and run the shared CLI, RPC, and SQLite contracts through the existing verification entry point. The Windows check SHALL use the same pinned strict OpenSpec validation as Linux and macOS. The disposable PostgreSQL 19 checks SHALL run on Linux and macOS with the existing target preflight and test-selection checks. Windows verification SHALL leave release distribution scoped to Linux and macOS.

#### Scenario: Check a candidate from a Windows verification seat

- **WHEN** the candidate's regular workspace check is run from a local Git checkout with the same SHA and history on native Windows
- **THEN** the workspace builds, the CLI starts, and the check exercises the shared CLI, RPC, and SQLite contracts
- **AND** the record identifies the MSVC host and target, shows native execution of the built executable, and records the path, child process, and file assertions

#### Scenario: Keep platform-specific assertions

- **WHEN** a test includes both a shared contract and a native boundary that Windows does not implement
- **THEN** the shared assertions still run on Windows and the native assertions still run on their supported platforms
- **AND** the review evidence compares the same-profile Nextest inventories by binary ID and test name, maps moved cases, and explains native-only omissions
