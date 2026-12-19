# Design

## Context

Native MSVC checks already exercise shared logic. The Windows implementation
of approved-code enrollment and foreground Worker restart has landed.
Live Member observation still needs a verified provider signal. An earlier
native Herdr trial verified three explicit inputs against Codex prompt hooks.
The replacement Codex process kept the same pane and terminal IDs and had a
new PID and session.
A second pane kept its own process and session. The trial compared the hook's
process ancestry, session payload and local transcript. Herdr `pane.get`
exposed no Codex session ID in that trial. The Azami Receipt path was untested. A Herdr pipe probe matched the server PID and found DACL
entries for the launch account and LocalSystem, with a high integrity label
in the elevated trial. Standard-user tests remain necessary.

## Goals / Non-Goals

- Let a standard Windows 11 x64 user install Azami with WinGet, enroll with
  an approved code, restart the foreground Worker, and complete a Task as
  a Codex Member in native Herdr.
- Preserve existing Server, RPC, capability negotiation, and Ledger shapes.
  If an upstream input contract needs an Azami wire or Ledger change, propose
  that change separately before using it.
- Keep this change open until stages 1–3 pass. Stage 1 has landed, with
  sign-out and sign-in and the full public-root TLS exercise still to verify.
  Enrollment and restart alone leave users without a way to complete a Task
  as a Windows Member. Resume stages 2 and 3 when the live identity check
  passes. Publish the Windows WinGet package only after the manual Member
  workflow passes on the installable build.
- A subsequent OpenSpec change would own stage 4, conditional automatic
  input and Delivery Receipts.
- Defer Task Scheduler, Job Object supervision, picker, automated setup,
  a second provider, ARM64, saved Windows Operator credentials, and pacman.

## Decisions

### 1. Enroll and restart the foreground Worker

Use the existing `azami worker join <HTTPS-origin> --code` and
`azami worker start` entry points. An Operator uses the existing approval path
on a supported client. Use hidden console input and restore echo on completion,
cancel, or error. Preserve ordinary TLS name validation and the existing
exact-origin private CA flow. Enable only the approved-code Worker path,
its existing recovery, protected Worker trust import and loading, foreground
start, and the authorized Member commands in stage 2. Preserve the early
`local_protected_state_unsupported` (69, `retry_safe: false`) for saved
Operator operations, Operator or combined enrollment, approval operations
requiring protected local state, legacy Worker pairing, and other unsupported
protected operations. Preserve parser errors and the existing explicit
Operator flow over public roots. In the supported Worker path, a broken,
unreadable, or invalid matching CA slot is a typed trust failure before
connection. Public roots are allowed only after establishing absence of the
matching slot. The unsupported Operator private-trust path retains its early
typed refusal for any matching slot it cannot use.

Place the final Worker bearer in Credential Manager using an Azami Worker
entry keyed by the canonical origin and the existing credential scope. It
must survive process restart and a new logon by the same user on that machine.
Use the existing keyring dependency if its native backend meets that lifetime
and access contract. Check the backend's limits with actual issued credentials.
Keep pending enrollment state, saved origin metadata and private CA material
in the existing protected-state boundaries under an Azami directory in
LocalAppData. Use a verified local filesystem and an explicit user-owned
DACL excluding unrelated accounts. Reject reparse points and redirected or
shared roots when the contract cannot be verified.
Reuse the current formats and validate origin, scope and state before use.

For file replacement, write a protected temporary regular file in the same
directory, flush it, then publish with Windows' same-volume replace operation.
Hold verified directory handles from the volume root to the destination,
with directory-list access and without delete sharing, through each
mutation. Verify the profile boundary and the owner/System DACL on every
protected directory and regular file. Reject reparse points. The enrollment
and recovery lock serializes origin changes, the pending-slot lock
serializes its replacement and removal, and CA imports share a writer lock
in the trust directory. The checked directory remains pinned after closing
the validated destination file handle, which Windows requires before
replacement. The protected directory's DACL denies other accounts the
rights to substitute either name. This preserves the namespace against
unrelated unprivileged accounts and concurrent Azami writers. The same
account, SYSTEM and local administrators remain trusted. Readers can
open the prior or newly published regular file, and a failed replacement
retains the prior file.

Check Credential Manager before Complete. An existing entry must accept its
current bearer and return it through normal selection. The pending-scoped
entry must accept the candidate and return it through the same route, and its
probe is then removed. Keep the protected pending record if any check fails.
After Complete, verify the activated bearer against the Server and promote it.
Reopen the saved Worker origin and select the final bearer before clearing
pending, including when a configuration file or environment already
supplies the same origin. A partial local commit uses the same Node and
candidate when resumed. A corrupt or inaccessible store reports a typed
failure with a recovery action. There is no unprotected file fallback.

### 2. Complete work from a seated CLI

#### Prove live identity before enabling Member commands

Run a read-only Azami feasibility check in a standard Windows 11 x64 logon
with a disposable native Herdr and Codex profile. Observe two live panes and
exercise session transitions directly in Codex. The observer must issue no
seat claim, permit, provider input or Task RPC. Record the source and
lifetime of the live identity, how it is bound to pane, terminal, process
creation time and same logon, and what event invalidates it. Prefer an
existing live provider signal. If a hook is needed, use the smallest
Codex identity-only hook supported by the provider's normal review and
approval flow. Show the user the hook and request approval in Codex.
Emit only the session and attachment data needed for the observation.
A hook report is useful only if the live source confirms it is still
current. Missing approval or missing or ambiguous evidence leaves the seat
unavailable. The manual workflow does not install a Delivery Receipt hook.

Prove the old identity is withdrawn when the same PID changes from thread
A to B, a delayed A signal arrives after B, another pane presents a separate
identity, or the same account signs out and logs in again. Observe both the
new binding and rejection of the old binding before any state-changing
operation. If the available signal cannot prove those cases, stop stage 2
and record the missing upstream evidence.

**Stage 2.1 stopped at the same-process thread switch.** In a standard-user
Windows 11 logon with native Herdr 0.9.5 and Codex CLI 0.179.0, `/new`
changed the active thread from A to B. The pane, Codex PID and creation time,
and Herdr pane revision stayed the same. The normally approved
`SessionStart` hook reported A when the first prompt was blocked before
inference. Before any prompt in B, Herdr exposed no thread ID and the last
hook signal still identified A. Codex's status screen confirmed the switch
for the trial. The screen is pane output and cannot authorize a seat.
No model calls were made.

Keep stages 2 and 3 on hold until Codex provides a live signal tied to the
running TUI. A switch notification must invalidate the prior thread before
input, or a read-only query must report the thread currently selected in that
TUI. The stage 2.1 checks must then pass, including rejection of late
signals. [Codex issue #52907](https://github.com/openai/codex/issues/52907)

Use native Herdr's existing JSONL named pipe and the current provider
observation boundary. Obtain the endpoint from configuration or the intended
Herdr session and treat environment identifiers as selectors. Use a local
pipe, the OS-reported server PID, process creation time and logon identity to
pin the live Herdr endpoint. Refuse a different logon, including a second
logon of the same account. In the stage 2.1 trial, the raw Herdr pipe
answered a read from a different logon of the same account. Azami's
same-logon rejection and the different-user case were untested. Same-logon
verification prevents mixing live observations and endpoints across logons.
The saved bearer belongs to the Windows account and is shared across its
logons. For any Azami-owned pipe, use a logon-SID access check, reject remote
clients, and verify OS-reported peer identity before admitting work.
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

The manual Worker advertises only `worker.connection-generation` and
`worker.observations` for its connection and observation. It does not
advertise `worker.delivery-offers`, `worker.delivery-input`,
`worker.delivery-receipts`, or other automatic-Delivery capabilities. Server
advertisements alone do not enable an offer stream or Receipt forwarding.
The Server returns `WorkerIncompatible` before reserving an offer and
records the existing deferred Delivery outcome (`worker_incompatible`
detail where the CLI supports it). Task creation still succeeds. No offer,
input permit, input, or Receipt is emitted for that manual delivery. Keep
ordinary foreground shutdown and reconnect behavior. The Member uses
`azami task list` and `azami task write TASK_ID --kind result` and the
coordinator uses the existing report read and Task close commands.

#### Compatibility window

These are checks within the supported protocol and Ledger compatibility
window. The v0.0.3 cutover from v0.0.2 uses a fresh Ledger and matching
Server, Worker and CLI builds under [ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md).
Mixed-version acceptance does not qualify a cross-cutover deployment.

| Combination in the normal compatibility window | Required behavior |
| --- | --- |
| Windows code join or resume against a Server | Require `auth.code-enrollment` over HTTPS and `worker.enrollment-inspection` to verify the Worker enrollment before local promotion. If either is missing, stop after non-mutating capability discovery, before Start, Resume, Complete or persisting a new pending attempt. Preserve the existing pending record, saved origin and credentials. Return `code_enrollment_unsupported` for missing code enrollment and `client_protocol_incompatible` for missing inspection (both exit 13, `retry_safe: false`). |
| Stage 1 Windows foreground Worker against a Server | Require `worker.connection-generation` before opening a generation. Maintain its heartbeat without advertising observation, delivery, input or Receipt capabilities. An incompatible Server returns `client_protocol_incompatible` (13, `retry_safe: false`) before opening the generation. |
| Stage 2 Windows Worker and seated CLI against a Server | Require `worker.connection-generation` and `worker.observations` for Worker readiness. Require `auth.member-credential` and `formation.shared-entry-v1` for the Member flow, plus `worker.member_identity` when using Member discovery. If the required feature is absent, return `client_protocol_incompatible` (13, `retry_safe: false`) for that operation. Check support with non-mutating negotiation before opening a Worker generation. No generation, observation or Delivery subscription is started on an unsupported Worker path. No Member preparation, command execution, or mutation is dispatched for an unsupported Member operation. Use only a non-mutating handshake or discovery to establish support. No fallback to legacy pairing, Operator authority, or a legacy mutation path. |
| Older Windows CLI with a compatible Server | It retains its early protected-state refusals. Upgrading the Server alone cannot enable Windows join or seated commands in that CLI. No migration of local credentials is triggered by a rejected command. |
| Older coordinator with a compatible Server and manual Windows Worker | If it supports the existing seating, Task and Report operations, it can seat the Member, create the Task, then read the Result and close it. It may show generic unavailability for automatic Delivery. It must not require a Receipt for manual completion. Document the manual path. If its required RPC or capability is absent, use the existing compatibility failure before mutation and use a compatible coordinator. |

The client repeats capability discovery before each enrollment RPC. If a
later peer drops support, stop before the affected RPC and retain all
recovery state already written. If Complete may have run, keep its marker,
candidate and Node evidence until the attempt can be resumed or the
activated bearer verified. If the bearer was already verified and saved,
retain that state until a retry confirms both stores. An initial capability
refusal still leaves existing local state untouched.

### 3. Publish the manual workflow through WinGet

Add the `x86_64-pc-windows-msvc` ZIP and SHA-256 sidecar to the same GitHub
Release as the macOS and Linux archives. Extend the existing candidate checks
and artifact allowlist. Use the following handoff for each RC and stable version.

1. A maintainer dispatches the existing platform-check workflow
   (`.github/workflows/platform-check.yml`) on the authorized candidate ref in
   the source repository with the intended version and full release commit.
   Enable the Windows package and attestation job only for this authorized
   candidate dispatch. The job checks that the workflow's source SHA and its
   actual checkout equal that commit and validates the version before building.
   After the signing decision, it generates the final ZIP, SHA-256 sidecar and GitHub build
   provenance over the final ZIP digest, then retains those bytes as a workflow
   artifact. If Authenticode is required, sign and timestamp the executable
   before making the ZIP. Neither the build nor signing is assumed reproducible.
   Pull request runs do not attest or publish.
2. On standard Windows, use a local WinGet manifest to install and upgrade
   the exact retained ZIP from the preceding package or a qualified test
   baseline. Keep the nested executable path, x64, user scope, portable alias
   and installer hash identical to the intended catalog manifest. Record the run
   ID, ZIP digest, installation results and Authenticode decision in the
   pre-tag evidence. Validate the actual installed binary under default OS
   settings. Herdr and Codex remain separate prerequisites.
3. The existing annotated version tag carries the approved Windows run ID and
   ZIP digest. Before the dist host creation or upload steps, the tag workflow
   (`.github/workflows/release.yml`) resolves the tag to its commit and fetches
   the selected run's Windows artifact. It checks the canonical repository,
   platform-check workflow identity, successful candidate dispatch, head SHA
   matching the tag commit, candidate version and approved digest. It verifies
   the checksum and candidate attestation against that digest, repository, signer workflow and
   source commit. It then publishes the retained ZIP and sidecar without a
   Windows rebuild, re-signing or a second build attestation. Missing, expired
   or mismatched artifacts or evidence stop publication before upload. Once a
   tag is public, changed bytes require a separately qualified version.
4. For Windows, users resolve the release tag to its full commit and run
   `gh attestation verify` on the downloaded ZIP with the expected repository,
   the platform-check workflow as `--signer-workflow`, and the tag commit as
   `--source-digest`. The Windows attestation was issued on the candidate
   ref, so this check uses the commit. The current macOS and Linux tag build,
   build attestations and `--source-ref refs/tags/<tag>` verification continue.

[Release candidate evidence](../../../docs/release-candidates.md)
[WinGet manifest documentation](https://learn.microsoft.com/en-us/windows/package-manager/package/manifest)
[Workflow dispatch](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/manually-run-a-workflow)
[GitHub Actions artifacts](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/download-workflow-artifacts)
[GitHub CLI attestation verification](https://cli.github.com/manual/gh_attestation_verify)

After the stable assets are public, submit the WinGet manifest with the
published ZIP URL and matching digest. Catalog delay or rejection leaves
WinGet pending or blocked. Homebrew publication and mise availability proceed
through their existing rules without waiting for the catalog. A rejected
manifest does not justify replacing the immutable archive.

Homebrew remains the documented macOS entry. Keep the existing tap and
Linuxbrew formula behavior during this change. Its removal has no dependency
on the Windows rollout. The documented Linux entry uses the existing x64
glibc archive with the explicit GitHub backend, such as
`mise use -g github:Miraius-LLC/azami`. Follow normal mise activation or use
`mise exec`. Verify executable resolution from a new shell and from Herdr
under the same mise environment. The asset name
`azami-x86_64-unknown-linux-gnu.tar.xz` identifies the target and archive
format. [mise GitHub backend](https://mise.jdx.dev/dev-tools/backends/github.html)

## Follow-up candidate — Stage 4 conditional automatic input

Stage 4 belongs to a separate OpenSpec change after a suitable upstream route
has been demonstrated. It is outside this change's implementation and
acceptance scope. The following criteria describe that future work.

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
evidence or an expired lease prevents input. The upstream route must honor
expiry at the actual write even if it has already accepted the operation.
Pause after the Server accepts
admission and the upstream route accepts the operation, before the route
applies any provider input. Suspend beyond expiry, then resume and release
the paused upstream operation. Require zero provider inputs and no Receipt
for that attempt. When the route proves that no input occurred, apply
existing deferred recovery. On interruption after
possible input, retain the indeterminate outcome and wait for Receipt or
reconciliation. Do not retry the same input or fall back to another route.

Use the existing hook, ACK, and deduplication contract with a protected
LocalAppData queue. Verify OS peer credentials, live pane and provider
session before accepting a correlated hook. A generic prompt hook by itself cannot establish
an Azami turn-start Receipt. The configured hook must match the admitted
Delivery to the provider event and existing Receipt stage.

Resolve the Receipt hook through the stable WinGet-managed alias or a stable
resolver in the same user environment. Verify install with one release and
upgrade to the next without reinstalling the hook, including an already
running provider process where supported. Preserve the provider's hook review
flow and the user's protected state.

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
depends on the accepted manual workflow from stage 2 and can ship before
stage 4. The later automatic input release must rerun the WinGet upgrade
check with an already-installed hook.

## Stage acceptance and size

Estimates count distinct Azami implementation, configuration, test and docs
files first touched at each stage. They are provisional until the live
identity feasibility check passes. Reused files are counted in their first
stage. External WinGet manifest and upstream provider changes are separate.

| Stage | Acceptance | Files |
| --- | --- | --- |
| 1. Enrollment and foreground restart | On native Windows 11 x64 as a standard user, enroll with an approved code using normal HTTPS and an exact-origin private CA. Interrupt at pending and final persistence boundaries, resume, and restart after sign-out with the same Node. Wrong origin, unauthorized file access, and invalid CA fail while preserving usable state. | 11–16 |
| 2. Seated manual work | After the read-only gate passes, start with an empty Windows profile and enroll. A coordinator on a separate terminal seats the Member and creates a Task. The Member lists it and writes a Result, then the coordinator reads it and closes the Task. Verify no reservation, input or Receipt. Reject a same-PID thread switch, delayed evidence, an adjacent pane, a new logon, a live pipe from a different logon of the same account, and a live pipe belonging to another user. | 12–18 |
| 3. WinGet and common release | Before tagging, qualify the final Windows ZIP and local manifest with exact-SHA standard-user install and upgrade evidence and a signing decision. Repeat the manual workflow with the installed build. Check that the tag workflow publishes the candidate ZIP bytes and the Windows attestation verifies against the tagged commit. Verify Homebrew and mise independently of WinGet catalog status. | 9–14 |

The manual WinGet release is approximately **32–48 files**. The estimate
excludes upstream changes, the external catalog manifest and deferred
features. The separate automatic-input follow-up is provisionally **11–17
additional Azami files**.
