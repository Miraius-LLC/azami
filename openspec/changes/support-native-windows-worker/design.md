# Design

## Context

Native MSVC checks already exercise shared logic. Windows-specific protected
files, saved Worker credentials, and live Member observation still need
implementations at their current boundaries. A native Herdr trial verified
three explicit inputs against Codex prompt hooks. The replacement Codex
process kept the same pane and terminal IDs and had a new PID and session.
A second pane kept its own process and session. The trial compared the hook's
process ancestry, session payload and local transcript. It did not cover the
Azami Receipt path. A Herdr pipe probe matched the server PID and found DACL
entries for the launch account and LocalSystem, with a high integrity label
in the elevated trial. Standard-user tests remain necessary.

## Goals / Non-Goals

- Let a standard Windows 11 x64 user install Azami with WinGet, enroll with
  an approved code, restart the foreground Worker, and complete a Task as
  a Codex Member in native Herdr.
- Preserve existing Server, RPC, capability negotiation, and Ledger shapes.
  If an upstream input contract needs an Azami wire or Ledger change, propose
  that change separately before using it.
- Defer Task Scheduler, Job Object supervision, picker, automated setup,
  a second provider, ARM64, saved Windows Operator credentials, and pacman.

## Decisions

### 1. Enroll and restart the foreground Worker

Use the existing `azami worker join <HTTPS-origin> --code` and
`azami worker start` entry points. An Operator uses the existing approval path
on a supported client. Use hidden console input and restore echo on completion,
cancel, or error. Preserve ordinary TLS name validation and the existing
exact-origin private CA flow.

Place the final Worker bearer in Credential Manager using an Azami Worker
entry keyed by the canonical origin and the existing credential scope. It
must survive process restart and a new logon by the same user on that machine.
Use the existing keyring dependency if its native backend meets that lifetime
and access contract. Check the backend's limits with actual issued credentials.
Keep pending enrollment state, saved origin metadata, private CA material,
and the later Receipt queue in the existing protected-state boundaries, under
an Azami directory in LocalAppData. Use a verified local filesystem, an
explicit user-owned DACL excluding unrelated accounts, and reject reparse
points and redirected or shared roots when the contract cannot be verified.
Reuse the current formats and validate origin, scope and state before use.

For file replacement, write a protected temporary regular file in the same
directory, flush it, then replace the destination atomically by a supported
Windows operation. Verify the parent and target on the handles used for
mutation and retain the prior complete state on a failed replacement. Use
existing exclusive-writer rules. Keep interrupted enrollment recoverable
across both stores. Retain the protected pending record until the final
bearer and associated origin metadata can be reopened, and use the existing
recovery flow on a partial commit. A corrupt or inaccessible protected store
reports a typed failure with a recovery action. There is no unprotected file
fallback. Queue creation and the receipt listener are deferred to automatic
input.

### 2. Complete work from a seated CLI

Use native Herdr's existing JSONL named pipe and the current provider
observation boundary. Obtain the endpoint from configuration or the intended
Herdr session and treat environment identifiers as selectors. Use a local
pipe, the OS-reported server PID, process creation time and logon identity to
pin the live Herdr endpoint. Refuse a different logon, including a second
logon of the same account. Herdr's account DACL alone is insufficient for
this check. For any Azami-owned pipe, use a logon-SID access check, reject
remote clients, and verify OS-reported peer identity before admitting work.
Reuse the existing local IPC boundary. The manual path reads Herdr directly
and adds no local broker. [Microsoft named pipe access rules](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)

Match the selected pane, terminal, live process identity (PID and creation
time), and current Codex session. Keep the binding tied to the Worker
observation generation. Prefer provider-owned session evidence correlated with
Herdr's live process observation. The spike's transcript read corroborated
the hook in the trial. It is an investigation aid and must not become a
production authority source. The first implementation must verify a supported
provider session signal in a standard-user logon before enabling Member
commands. If Herdr learns that session from an integration, require live
process correlation and freshness on replacement, not a remembered pane ID
or an unbound integration report. Reject missing, mismatched, or ambiguous
bindings. Recheck local evidence before sending a command that changes state
and retain existing single-use Member preparation, server generation,
placement, and authorization checks. ADR 0003 continues to trust the
enrolled OS account. There is no cross-agent isolation within that account.

Negotiate the existing observation and Member capabilities, and leave
automatic Delivery input off. A compatible peer can offer work under existing
protocol behavior. Use the existing unavailable/deferred path when an offer
arrives without an input route. Keep the Task available to the authorized
Member via `azami task list`, accept an ordinary Result through
`azami task write TASK_ID --kind result`, and let the coordinator read and
close it. Show the manual path and the absence of a Delivery Receipt
explicitly.
No hook is installed for this workflow. Keep normal foreground shutdown and
reconnect behavior.

### 3. Publish the manual workflow through WinGet

Add the `x86_64-pc-windows-msvc` ZIP, SHA-256 sidecar and build provenance to the
same versioned GitHub Release as the two existing archives. Keep the Windows
candidate build and native acceptance tied to the release source revision.
Use the existing release workflow, candidate checks, and artifact allowlist.
The initial WinGet manifest should reference the final ZIP URL and hash and
use the ZIP's actual executable path with `InstallerType: zip`,
`NestedInstallerType: portable`, x64 and the `azami` command alias. Validate
the local manifest before submitting it to the community catalog. Herdr and
Codex remain separate prerequisites. [WinGet manifest documentation](https://learn.microsoft.com/en-us/windows/package-manager/package/manifest)

Use the portable package's current catalog requirements and a standard-user
clean install, upgrade, and execution test to decide whether Authenticode is
a first-release condition. If a catalog rule or verified default install or
execution blocker requires it, sign and timestamp the executable before
packaging and hash the final ZIP. Record the observed policy and test outcome.
Do not ask users to lower their OS settings. SHA-256 and build provenance have
independent verification roles.

Homebrew uses the existing Apple silicon archive and tap. Move the formula
and first-use docs to macOS, with an upgrade note for prior Linux Homebrew
users. On Linux use the existing x64 glibc archive with the explicit GitHub
backend, `mise use -g github:Miraius-LLC/azami`. There is no registry entry to
maintain. The asset name `azami-x86_64-unknown-linux-gnu.tar.xz` identifies the
target and archive format. Keep one runnable `azami` executable discoverable
after unpacking and verify automatic selection against real release assets.
The common tag versions the asset URLs. Homebrew and WinGet update after
the assets are public. [mise GitHub backend](https://mise.jdx.dev/dev-tools/backends/github.html)

Once the Windows Receipt hook exists, install its command via a stable
WinGet-managed alias or a stable resolver for that alias in the same user
environment. Avoid embedding WinGet's versioned executable directory in
settings. If the hook cannot find the command through its actual environment,
solve that within its existing installer/resolution path. Test install with
one release, upgrade to the next, and verify the existing hook without
reinstalling it, including the provider process started before the upgrade
where supported. A successful upgrade must preserve credentials and protected
state in either stage. Keep the existing provider hook-review flow.

### 4. Enable automatic input only after the upstream contract holds

Ask Codex upstream how a Windows client can reach the native input endpoint
of an **already running** Codex TUI and target its active thread. The route
must expose a live identity that can be correlated with the observed pane
process and reject a different thread before applying input. A new stdio
app-server, import of a past transcript, and starting a new thread do not
establish a route to that TUI. Reuse the existing per-pane attachment and
conditional enqueue criteria. The macOS ordering probe in that design
accepted a queue request for the old thread after `/clear`. Windows support
for an otherwise equivalent queue would still need the conditional check.
Test switch-first and enqueue-first ordering, including `/clear`, a loaded
thread switch, and a fork. [Codex App Server](https://learn.chatgpt.com/docs/app-server)
[Per-pane attachment and ordering probe](../own-codex-pane-sessions/design.md#require-conditional-native-enqueue)

If that route is unavailable, ask Herdr upstream for a conditional input
operation that verifies the terminal and expected process identity and
provider session or session generation at commit, then returns a distinct
stale/no-input outcome on mismatch. The check and write must share the
same authority as the PTY input and the provider's live session transition.
PID and creation time distinguish process instances, and a provider session
generation distinguishes in-process session changes. A read followed by
generic `pane.send_input` cannot establish the condition. Use one verified
route. [Herdr socket API](https://herdr.dev/tui/docs/socket-api/)

Keep the existing binding and one-time input permit and recheck the target
before the side effect. Use a suspend-inclusive monotonic source such as
the biased Windows interrupt-time clock for that lease only. Missing clock
evidence or an expired lease prevents input. When the route proves that no
input occurred, apply existing deferred recovery. On interruption after
possible input, retain the indeterminate outcome and wait for Receipt or
reconciliation. Do not retry the same input or fall back to another route.

Use the existing hook, ACK, and deduplication contract with the protected
queue. Verify OS peer credentials, live pane and provider session before
accepting a correlated hook. A generic prompt hook by itself cannot establish
an Azami turn-start Receipt. The configured hook must match the admitted
Delivery to the provider event and existing Receipt stage.

Use [ADR 0005](../../../docs/adr/0005-storage-and-speed.md#library-baseline)
for Windows dependencies. Keep raw platform access behind safe library APIs
at its existing owning boundary. If the necessary safe API is missing,
resolve that dependency before enabling the affected stage. No workspace
unsafe Rust is permitted.

## Risks / Trade-offs

Herdr's process detection and the spike's successful pane writes establish
a workable terminal path. Both can coexist with a race on session replacement.
Stage 2 therefore depends on a verified live provider signal for authorization,
and stage 4 depends on a stronger, conditional input operation. Stage 3
can ship the manual workflow before stage 4. The later automatic input
release must rerun the WinGet upgrade check with an already-installed hook.

## Stage acceptance and size

Estimates count distinct Azami implementation, configuration, test and docs
files first touched at each stage. Reused files are counted in their first
stage. External WinGet manifest and upstream provider changes are separate.

| Stage | Acceptance | Files |
| --- | --- | --- |
| 1. Enrollment and foreground restart | On native Windows 11 x64 as a standard user, enroll with an approved code using normal HTTPS and an exact-origin private CA. Interrupt at pending and final persistence boundaries, resume, and restart after sign-out with the same Node. Wrong origin, unauthorized file access, and invalid CA fail while preserving usable state. | 11–16 |
| 2. Seated manual work | An authorized Codex Member reads the Task list, writes a Result, and the coordinator reads and closes it. A second pane, replacement session, stale observation, different logon, and failed TLS cannot inherit authority. Negotiation advertises no automatic input, assigns no Receipt to manual work, and leaves existing macOS/Linux delivery functioning. | 12–18 |
| 3. WinGet and common release | Verify install, upgrade and uninstall under a standard account, then repeat enrollment, saved-state restart and the manual workflow with an installed build. Verify the macOS Homebrew and Linux mise archives from the same release tag. | 9–14 |
| 4. Conditional automatic input | On the verified route, one Task reaches the intended live session and produces one correlated Receipt. Prove no input for a changed pane, replaced process or in-process thread change at commit, or expired permit after sleep. Verify hold on uncertain input, queue resume and deduplication after restart, and the existing hook across WinGet upgrade. | 11–17 |

The manual WinGet release is approximately **32–48 files**. Automatic input
adds **11–17**, for **43–65 files** in Azami. Upstream changes, the catalog
manifest, deferred features, and this design-only commit are outside the count.
