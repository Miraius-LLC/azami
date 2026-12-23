# 0016 — Native Windows Worker

**Status** Accepted. Approved-code enrollment and the foreground Worker
have landed. The Windows release package still needs qualification.

## Context

The native MSVC workspace checks cover shared CLI, RPC, and Ledger contracts.
Approved-code enrollment and foreground Worker restart have landed. A
Windows user should also be able to accept a Task in a native Herdr pane,
write a Result, and have the coordinator close the Task.

A Windows 11 trial with Herdr 0.9.5 and Codex CLI 0.179.0 linked injected test
input to the expected pane, Codex process, session, and prompt hook. A second
pane and a new Codex process in the original pane produced distinct sessions.
The trial rejected a stale observation before sending. Herdr's generic input
calls accept a pane ID. Their interface provides no conditional write against
the observed process and provider session.

## Decision

Ship the manual workflow first for Windows 11 x64, a standard local user,
native Herdr, one provider (Codex), and a foreground Worker. Use the
owned foreground Codex client in
[ADR 0017](0017-own-member-sessions.md). Reuse approved-code enrollment
and the existing Member preparation and execution flow. The Worker advertises
its connection generation and observations. The Server defers automatic Task
input before reserving an offer. The coordinator can close a Task after reading
the Result written by the authorized Member.

Keep the Worker bearer in Windows Credential Manager and use an owner-protected
LocalAppData directory for restartable local state. Scope the bearer to the
existing Worker origin and role. Bind local IPC to the same Windows logon,
verify the live provider endpoint and seat, and keep the server's placement
and generation checks. The logon check guards observation identity. The
bearer stays scoped to the OS account and origin across logons. Preserve
the OS-user trust boundary from
[ADR 0003](0003-protocol-transport-and-auth.md). Processes run by one account
remain within that account's trust boundary.

A verified owned conversation can receive ordinary Messages through its
same-logon connection. The Message capability is negotiated independently and
uses the current placement, the live owner, and confirmation from its Codex turn.
Automatic Task input is follow-up work. It requires a live launch at input
admission and the existing Delivery permit, recovery and Receipt guarantees.
An independently launched Windows Codex TUI cannot supply Member authority or
receive automatic Delivery through this path.

Before publishing a Windows x64 ZIP, qualify it as a standard user against
the exact source revision for the macOS and Linux archives. The planned
platform-check candidate job must attest those ZIP bytes, and the tag
workflow must verify and publish the same bytes unchanged. The current
[release workflow](../release.md#release-assets) builds and publishes the
macOS and Linux archives. Use a matching Windows source build for
[the current walkthrough](../architecture/agent-and-shell-integration.md#try-the-installed-windows-worker).

WinGet catalog review will run independently of Homebrew and mise. The
distribution plan uses Homebrew on macOS, WinGet on Windows, and mise on
Linux. Existing Linuxbrew tap support is retained.

## Consequences

The manual workflow uses the current RPC, authorization and Ledger
contracts. Standard-user validation covers pre-prompt thread identity,
picker, user interaction, revocation and a Task-to-Result round trip.
WinGet requires the same workflow through the installed build and the
v0.0.3 gates in ADR 0017. Managed process supervision and additional
platforms remain follow-up work.

See the [implementation design](../../openspec/changes/support-native-windows-worker/design.md)
for stage acceptance.
