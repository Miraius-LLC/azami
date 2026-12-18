# 0016 — Native Windows Worker

**Status** Proposed.

## Context

The native MSVC workspace checks cover shared CLI, RPC, and Ledger contracts.
Windows still refuses operations that need protected Worker state or a verified
seat. A Windows user should be able to accept a Task in a native Herdr seat,
write a Result, and have the coordinator close the Task.

A Windows 11 trial with Herdr 0.9.5 and Codex CLI 0.179.0 linked injected test
input to the expected pane, Codex process, session, and prompt hook. A second
pane and a new Codex process in the original pane produced distinct sessions.
The trial rejected a stale observation before sending. Herdr's generic input
calls accept a pane ID. Their interface provides no conditional write against
the observed process and provider session.

## Decision

Ship the manual workflow first for Windows 11 x64, a standard local user,
native Herdr, one provider (Codex), and a foreground Worker. Reuse approved-code
enrollment and the existing Member preparation and execution flow. Keep
automatic input and Delivery Receipts unavailable on this path. The Worker
advertises connection generation and observations. The Server defers automatic
delivery before reserving an offer. The coordinator
can close a Task after reading the Result written by the authorized Member.

Keep the Worker bearer in Windows Credential Manager and use an owner-protected
LocalAppData directory for restartable local state. Scope the bearer to the
existing Worker origin and role. Bind local IPC to the same Windows logon,
verify the live provider endpoint and seat, and keep the server's placement
and generation checks. The logon check guards observation identity. The
bearer stays scoped to the OS account and origin across logons. Preserve
the OS-user trust boundary from
[ADR 0003](0003-protocol-transport-and-auth.md). Processes run by one account
remain within that account's trust boundary.

Automatic input belongs to a separate change. It requires a route that
verifies the intended live provider session as it applies the input. Prefer the existing Codex native
route if it can address the already running TUI thread on Windows. A Herdr
operation with an input-time check of the process and provider session is the
alternative. Reuse the existing Delivery permit, recovery, and Receipt
semantics. Hold uncertain outcomes for reconciliation.

Use the same release tag and source revision for the existing macOS and Linux
archives and the Windows x64 ZIP. Qualify the final Windows package
with standard-user exact-SHA evidence before tagging. The platform-check
candidate job attests the final Windows bytes. The tag workflow verifies the
candidate against the tagged commit and publishes that ZIP unchanged.
WinGet catalog review
runs independently of Homebrew and mise. The documented default is Homebrew
on macOS, WinGet on Windows, and mise on Linux. Existing Linuxbrew tap support
is retained.

## Consequences

The manual workflow can ship before upstream input work completes. It uses the
current RPC, authorization and Ledger contracts. Standard-user validation on
Windows is required because the initial pipe trial ran from an elevated SSH
context. The live provider identity must survive the read-only feasibility
check before seating and manual commands are enabled. Managed process
lifecycle and additional platforms remain follow-up work.

See the [implementation design](../../openspec/changes/support-native-windows-worker/design.md)
for stage acceptance and the exact upstream acceptance criteria.
