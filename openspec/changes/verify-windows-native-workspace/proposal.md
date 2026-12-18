# Proposal

## Why

A Windows machine should be able to run Azami's workspace checks when other development machines are busy. Unix storage and test fixtures currently prevent a native MSVC build and verification run before the shared CLI, RPC, and Ledger contracts can be exercised.

## What Changes

- Build the workspace with native Windows MSVC and run the shared checks against SQLite and disposable PostgreSQL 19.
- Give operations that require local protected state a typed Windows refusal before they change local state or begin enrollment. Keep explicit invocation credentials usable on paths that need no protected state.
- Run shared contract tests on Windows and keep OS-specific tests on the platforms that implement those boundaries.
- Use the same pinned OpenSpec validator and PostgreSQL preflight on Windows. Record the results and the OS-specific cases in the development verification evidence.
- Keep the release and installation platforms at Linux and macOS. Windows Worker operation and the separate release fixture migration are outside this change.

## Capabilities

### Modified Capabilities

- `cli-failures` — Require a typed, side-effect-free refusal for protected local state on Windows.
- `develop-ci` — Define how the existing workspace verification runs natively on Windows and how its coverage is reported.

## Impact

The affected areas are the config crate's Unix storage boundary, the CLI command entry points and diagnostics, shared test fixtures, the OpenSpec check launcher, and development verification. The RPC, Ledger, credential formats, and release targets keep their current contracts.
