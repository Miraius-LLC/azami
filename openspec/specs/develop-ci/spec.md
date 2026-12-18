# develop-ci Specification

## Purpose

Route development, pull request, and platform checks through their designated workflows.

## Requirements

### Requirement: Run development checks once per event

The repository SHALL run documentation validation, a redacted Git history
secret scan, and the existing Rust checks with their PostgreSQL service
exactly once for each push to `develop` and each pull request targeting
`develop` or `main`.

#### Scenario: Direct push to develop

- **WHEN** a commit is pushed to `develop`
- **THEN** CI checks tracked documentation, scans Git history, and invokes
  the reusable Rust and PostgreSQL workflow once

#### Scenario: Pull request targeting develop or main

- **WHEN** a pull request targeting `develop` or `main` triggers CI
- **THEN** CI checks documentation from the merge base through the pull
  request head, scans Git history, and invokes the reusable Rust and
  PostgreSQL workflow once

#### Scenario: Direct push to main

- **WHEN** a commit is pushed to `main`
- **THEN** the Rust and PostgreSQL workflow starts directly once

### Requirement: Support fork contributions with read-only permissions

Pull request checks SHALL use read-only repository permissions and SHALL
run without repository secrets.

#### Scenario: Pull request from a fork

- **WHEN** a contributor opens or updates a pull request from a fork and
  GitHub allows the checks to start
- **THEN** the jobs can obtain the public check tools and run the same
  checks without repository secrets or write permissions

### Requirement: Keep platform checks independently callable

The platform workflow SHALL retain its own manual and reusable triggers.

#### Scenario: Run platform checks on demand

- **WHEN** the platform workflow is dispatched or called directly
- **THEN** it runs on its own without starting the development workflow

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
