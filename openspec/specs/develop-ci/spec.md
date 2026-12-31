# develop-ci Specification

## Purpose

Verify release candidates across Linux, macOS, and Windows through the manual platform workflow.

## Requirements

### Requirement: Run platform checks on demand for an exact candidate commit

Branch pushes and pull requests SHALL NOT start hosted check workflows. The `platform check` workflow SHALL start only on manual `workflow_dispatch` for an `expected_commit` SHA and verify that every job checked out that exact revision. It SHALL run tracked documentation validation, a redacted Git history secret scan, advisory, release-workflow, plugin-compatibility, and workspace checks across Linux (with PostgreSQL 19), macOS (with a disposable Keychain check), and Windows MSVC.

#### Scenario: Dispatch platform checks for a candidate commit

- **WHEN** a maintainer dispatches `platform check` with `expected_commit`
- **THEN** Linux, macOS, and Windows verify the exact revision and run their platform workspace checks without starting any branch-push workflow

### Requirement: Run platform check jobs with read-only permissions

The Linux and native matrix check jobs SHALL use read-only repository
permissions and SHALL run without repository secrets.

#### Scenario: Execute check jobs without elevated permissions

- **WHEN** `platform check` runs its Linux, macOS, and Windows verification jobs
- **THEN** those check jobs obtain the pinned public check tools and complete with `contents: read` permissions and no repository secrets

### Requirement: Verify shared workspace contracts on native Windows

The development workspace SHALL build with Windows MSVC and run the shared CLI, RPC, and SQLite contracts through the existing verification entry point, using the same pinned strict OpenSpec validation as Linux and macOS. Disposable PostgreSQL 19 checks SHALL run on Linux and macOS with the existing target preflight and test-selection checks. With `package_version`, `platform check` SHALL verify third-party notices and build and attest the Windows candidate ZIP.

#### Scenario: Check a candidate from a Windows verification seat

- **WHEN** the candidate's regular workspace check is run from a local Git checkout with the same SHA and history on native Windows
- **THEN** the workspace builds, the CLI starts, and the check exercises the shared CLI, RPC, and SQLite contracts
- **AND** the record identifies the MSVC host and target, shows native execution of the built executable, and records the path, child process, and file assertions

#### Scenario: Keep platform-specific assertions

- **WHEN** a test includes both a shared contract and a native boundary that Windows does not implement
- **THEN** the shared assertions still run on Windows and the native assertions still run on their supported platforms
- **AND** the review evidence compares the same-profile Nextest inventories by binary ID and test name, maps moved cases, and explains native-only omissions
