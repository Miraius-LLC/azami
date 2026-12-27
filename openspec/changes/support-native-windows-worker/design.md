# Design

## Context

Native MSVC checks exercise shared logic. Approved-code enrollment and
foreground Worker restart have landed. Windows Member work uses the owned
Codex launch in [ADR 0017](../../../docs/adr/0017-own-member-sessions.md).

## Goals / Non-Goals

- Let a standard Windows 11 x64 user install Azami with WinGet, enroll with
  an approved code, restart the foreground Worker and complete a Task from
  an Azami-owned Codex conversation in a native Herdr pane.
- Keep this change open until stages 1–3 pass. Stage 1 still needs
  sign-out and sign-in and the full public-root TLS exercise.
- Preserve existing Server, RPC, capability negotiation and Ledger shapes.
- Defer automatic input and Receipts, Task Scheduler, background process
  supervision, automated setup, a second Windows provider, ARM64, saved
  Windows Operator credentials and pacman. Reuse the existing picker.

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
protected directory and regular file. Reject reparse points. The protected
store assigns the current token's user as owner of new directories and staged
files, including newly created locks and append-only files. This also works
when the token defaults new objects to Administrators. Existing entries are
still verified against the user as owner.

The enrollment and recovery lock serializes origin changes, the pending-slot lock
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

Qualify the standard-user Windows launch against the
[common owned-session design](../archive/2026-12-27-own-member-sessions/design.md#one-foreground-client-owns-the-conversation).
The foreground client gets its one thread ID from its Codex App Server
stdio connection before the first prompt. Herdr provides a native pane and
the existing picker uses the Worker observation and Server revision.
Require the current launch for Task list and Result. A stock TUI
cannot become an eligible seat through a hook, restored ID or reused pane.
Test approval, refusal, interruption and exit, including exit during
approval. [Codex App Server](https://learn.chatgpt.com/docs/app-server)

Use local named pipe endpoints with same-logon verification for the
Azami control path and verify the OS-reported Herdr server process and
its logon before using its pane observations. Refuse a different logon
of the same account and another user before admitting work. Reject remote
clients for Azami-owned endpoints and verify the OS-reported peers.
Same-logon verification keeps observations attached to the intended
logon. A saved Worker bearer remains scoped to the account and origin.
[Microsoft named pipe access rules](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)

Run stale launch, replacement, adjacent pane, relogon and disconnection
checks using the shared Member authorization contract. Keep the
foreground Worker's generation and observation capabilities. For an
owned seat also require the common positive owned-launch capability.
The manual Windows Worker omits automatic offer, input and Receipt
capabilities.
The Server retains Tasks and defers with the existing Worker
incompatibility before offer reservation. Verify the standard-user
Task-to-Result workflow with a separate coordinator and no Receipt hook.

#### Stage 2 live identity trial

In a standard-user Windows 11 logon with Herdr 0.9.5 and Codex CLI 0.179.0,
`/new` changed the stock TUI's active thread from A to B without changing
the pane, PID, process creation time or Herdr revision. Before input in B,
Herdr exposed no thread ID and the last normally approved
`SessionStart` signal still identified A. The trial made zero model calls.
The raw Herdr pipe answered a read from a different logon of the same
account. Azami's same-logon rejection and the other-user case were untested.
The stalled stock-TUI route is superseded by the owned launch.
[Codex issue #52907](https://github.com/openai/codex/issues/52907)

#### Compatibility window

These are checks within the supported protocol and Ledger compatibility
window. The v0.0.3 cutover from v0.0.2 uses a fresh Ledger and matching
Server, Worker and CLI builds under [ADR 0013](../../../docs/adr/0013-fresh-ledger-release-cutover.md).
Mixed-version acceptance does not qualify a cross-cutover deployment.

| Combination in the normal compatibility window | Required behavior |
| --- | --- |
| Windows code join or resume against a Server | Require `auth.code-enrollment` over HTTPS and `worker.enrollment-inspection` to verify the Worker enrollment before local promotion. If either is missing, stop after non-mutating capability discovery, before Start, Resume, Complete or persisting a new pending attempt. Preserve the existing pending record, saved origin and credentials. Return `code_enrollment_unsupported` for missing code enrollment and `client_protocol_incompatible` for missing inspection (both exit 13, `retry_safe: false`). |
| Stage 1 Windows foreground Worker against a Server | Require `worker.connection-generation` before opening a generation. Maintain its heartbeat without advertising observation, delivery, input or Receipt capabilities. An incompatible Server returns `client_protocol_incompatible` (13, `retry_safe: false`) before opening the generation. |
| Stage 2 Windows Worker and seated CLI against a Server | Require `worker.connection-generation`, `worker.observations` and the common owned-launch capability for Worker seat readiness. Require `auth.member-credential` and `formation.shared-entry-v1` for the Member flow, plus `worker.member_identity` when using Member discovery. If the required feature is absent, return `client_protocol_incompatible` (13, `retry_safe: false`) for that operation. Check support with non-mutating negotiation before opening a Worker generation. No generation, observation or Delivery subscription is started on an unsupported Worker path. No Member preparation, command execution, or mutation is dispatched for an unsupported Member operation. Use only a non-mutating handshake or discovery to establish support. No fallback to legacy pairing, Operator authority, or a legacy mutation path. |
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

Any Windows automatic Delivery work belongs to a separate change. It
must target the owned launch, reuse existing admission and Receipt
semantics, and hold an uncertain attempt for reconciliation. The owner
must refuse expired input at the actual handoff. In particular, suspend
after admission and before provider input, wait past expiry and resume.
Require zero input and zero Receipts. Qualify any Receipt hook across
WinGet upgrades using the stable installed alias.

Use [ADR 0005](../../../docs/adr/0005-storage-and-speed.md#library-baseline)
for dependencies. Keep platform access behind safe library APIs. No
workspace unsafe Rust is permitted.

## Risks / Trade-offs

The Windows adapter must prove logon binding and process cleanup in a
standard-user session. Use the shared failure and authorization checks
before enabling Member commands. Stage 3 requires the installed package
to complete the stage 2 workflow and the other v0.0.3 Member release
gates to pass. The Windows job's pre-tag evidence includes the owned
pane and full Task-to-Result walkthrough as well as install and upgrade.

## Stage acceptance and size

| Stage | Acceptance | Files |
| --- | --- | ---: |
| 1. Enrollment and restart | Complete the remaining sign-out, sign-in and public-root TLS checks. | Implementation landed |
| 2. Manual owned Codex | Qualify standard-user Herdr and Codex, same-logon ownership, picker, revocation, and Task-to-Result completion against the common acceptance. | 6–10 Windows-specific |
| 3. WinGet | Qualify the exact Windows ZIP before tagging and prove the installed workflow, publication and independent channels. | 9–14 |

The remaining Windows-specific estimate is **15–24 files**, in addition
to shared owner and Codex work. The cross-provider total is in the
[common design](../archive/2026-12-27-own-member-sessions/design.md#risks--trade-offs).
