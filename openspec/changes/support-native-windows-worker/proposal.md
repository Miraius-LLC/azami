# Proposal

## Why

The native Windows CLI builds and checks successfully, but a Windows user
can enroll and restart the foreground Worker, but still needs an
authorized Member seat to complete a Task. A WinGet release provides an
entry point for the manual workflow. Automatic input is a separate follow-up.

## What Changes

- Support approved-code enrollment, foreground Worker restart, and a manual
  Task-to-Result workflow on Windows 11 x64 under a standard user account,
  using a native Herdr pane and an
  [Azami-owned Codex conversation](../archive/2026-12-27-own-member-sessions/proposal.md).
- Use Windows Credential Manager and a protected LocalAppData directory.
  Verify the local logon, pane, processes, and owned conversation through the
  existing Member authorization flow.
- Advertise connection generation and observations for manual work. Keep
  automatic input and Delivery Receipts outside this change.
- Add a Windows ZIP to the common Release. Document Homebrew for Apple
  silicon macOS, WinGet for Windows x64, and mise for Linux x64 glibc.

## Capabilities

### New Capabilities

- `windows-worker` — Native Worker enrollment, foreground operation,
  and authorized manual Member commands.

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
a separate change with owned-input prerequisites described in the design.
