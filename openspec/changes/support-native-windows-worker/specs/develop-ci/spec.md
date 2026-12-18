## MODIFIED Requirements

### Requirement: Verify shared workspace contracts on native Windows

Native MSVC workspace checks SHALL use the shared verification entry point
for CLI, RPC and SQLite contracts and the same pinned strict OpenSpec
validation as Linux and macOS. Disposable PostgreSQL 19 checks SHALL stay
on Linux and macOS with existing preflight and test selection. Windows
release evidence SHALL qualify only the x64 manual Worker package before
tagging.

#### Scenario: Check a candidate from a Windows verification seat

- **WHEN** the candidate's regular workspace check is run from a local Git checkout with the same SHA and history on native Windows
- **THEN** the workspace builds, the CLI starts, and the check exercises the shared CLI, RPC, and SQLite contracts
- **AND** the record identifies the MSVC host and target, shows native execution of the built executable, and records the path, child process, and file assertions

#### Scenario: Keep platform-specific assertions

- **WHEN** a test includes both a shared contract and a native boundary that Windows does not implement
- **THEN** the shared assertions still run on Windows and the native assertions still run on their supported platforms
- **AND** the review evidence compares the same-profile Nextest inventories by binary ID and test name, maps moved cases, and explains native-only omissions

#### Scenario: Qualify the Windows package before tagging

- **WHEN** an RC or stable candidate includes native Windows Worker distribution
- **THEN** the exact-SHA evidence before tagging identifies the final ZIP and its checksum and provenance, records the Authenticode decision and the successful candidate workflow run, and shows local-manifest install and upgrade of the retained ZIP under a standard Windows account
- **AND** when signing is required the checksum and provenance cover the final ZIP containing the signed executable
