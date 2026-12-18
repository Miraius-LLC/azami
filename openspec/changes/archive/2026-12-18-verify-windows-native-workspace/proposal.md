# Proposal

## Why

Run the existing CLI, RPC, and Ledger contracts on native Windows to detect path, child process, filesystem, and MSVC linking differences that Linux and macOS cannot exercise. The Windows machine also adds capacity for the workspace checks.

## What Changes

- Build the workspace with native Windows MSVC and run the shared CLI, RPC, and SQLite checks. Run the existing disposable PostgreSQL 19 checks on Linux and macOS.
- Give operations that require local protected state a typed Windows refusal before they change local state or begin enrollment. Keep explicit invocation credentials usable on paths that need no protected state.
- Run shared contract tests on Windows and keep OS-specific tests on the platforms that implement those boundaries.
- Use the same pinned OpenSpec validator on Windows. Keep the existing PostgreSQL preflight and record the OS-specific cases in the development verification evidence.
- Keep the release and installation platforms at Linux and macOS. Windows Worker operation and the separate release fixture migration are outside this change.

## Capabilities

### Modified Capabilities

- `cli-failures` — Require a typed, side-effect-free refusal for protected local state on Windows.
- `develop-ci` — Define how the existing workspace verification runs natively on Windows and how its coverage is reported.

## Impact

The affected areas are the config crate's Unix storage boundary, the CLI command entry points and diagnostics, shared test fixtures, the OpenSpec check launcher, and development verification. The RPC, Ledger, credential formats, and release targets keep their current contracts.
