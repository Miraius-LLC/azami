# Proposal

## Why

The native Windows CLI builds and checks successfully, but a Windows user
cannot yet enroll a Worker and complete a Task from an authorized Member
seat. A WinGet release with that manual workflow gives users an entry point
while the automatic input route is still being verified.

## What Changes

- Support approved-code enrollment, foreground Worker restart, and a manual
  Task-to-Result workflow on Windows 11 x64 under a standard user account,
  using native Herdr and one provider, Codex.
- Use Windows Credential Manager and a protected LocalAppData directory.
  Verify the local logon, pane, processes, and provider session through the
  existing Member authorization flow.
- Advertise automatic input only after a Windows route can validate the
  intended live session as part of input and produce a correlated Receipt.
- Add a Windows ZIP to the common Release. Document Homebrew for Apple
  silicon macOS, WinGet for Windows x64, and mise for Linux x64 glibc.

## Capabilities

### New Capabilities

- `windows-worker` — Native Worker enrollment, foreground operation,
  authorized Member commands, and the gate for automatic input.

### Modified Capabilities

- `cli-failures` — Enable the manual Windows Worker protected-state paths
  while preserving early refusal for unsupported protected operations.
- `develop-ci` — Qualify the Windows release target with pre-tag exact-SHA
  evidence while preserving the shared native checks.
- `release-distribution` — Add the Windows ZIP, qualify WinGet independently,
  and document each operating system's default package manager.

## Impact

The work touches local configuration and credentials, the CLI and Worker,
the Herdr adapter, native tests, and release tooling and documentation.
Existing RPC methods, message schemas, server-side authority, and Ledger
formats are sufficient for the manual workflow. Automatic input remains
conditional on the provider route described in the design.
