# Proposal

## Why

The native Windows CLI supports enrollment and a manual seated workflow.
The release candidate must qualify limited interactive login startup and
ordinary-terminal Task pickup on installed Windows builds.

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
- `service-autostart` — Qualify the owned, console-free Windows login task.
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
