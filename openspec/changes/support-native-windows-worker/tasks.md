# Tasks

## 1. Enroll and restart the foreground Worker

- [x] 1.1 Add the Windows Credential Manager Worker store and protected
  LocalAppData files at the existing configuration boundaries. Verify the
  supported filesystem, permissions, atomic replacement, and recoverable
  enrollment across the file and credential stores.
- [x] 1.2 Enable approved-code Worker join, recovery, trust import and
  foreground start with hidden code input, pinned origin trust and normal TLS
  name validation. Check both enrollment capabilities before Start, Resume,
  Complete or persisting new pending state. Verify missing capabilities leave
  existing pending state intact. In `windows_protected_state.rs`, keep early
  refusal tests for unsupported invocations with stdin open and no connection
  or writes allowed. Add supported Worker fixtures for valid, missing, broken and
  unreadable matching CA slots, including a dangling junction and a held file.
  Verify no public-root fallback or connection on a broken or unreadable slot.
  Keep parser and explicit-Operator tests, including a missing credential.
- [ ] 1.3 On standard-user Windows 11 x64, enroll with Operator approval and
  restart the foreground Worker after sign-out with the same Node.
  Verify interrupted local writes, the private-CA path and ordinary TLS.
  On a standard-user Windows 11 logon, a disposable private-CA Server accepted
  approval resumed after interruption and both foreground starts under the same
  Node. Sign-out and sign-in remain unverified because the follow-up
  shared an existing interactive logon. The public-root TLS round trip
  has not been run and is awaiting a disposable Server with a publicly
  trusted HTTPS endpoint.
  The follow-up used a candidate on PATH in an unelevated Windows 11
  logon, with empty Azami directories and no Credential Manager entry
  for the test origin. The requester completed live code approval over
  name-verified private-CA HTTPS and saved its Worker credential in
  Credential Manager. Two foreground starts in that logon authenticated
  as the same Node with distinct connection generations.

## 2. Complete a Task from an owned Codex conversation

- [ ] 2.1 In a standard-user Windows 11 x64 logon, qualify the dedicated
  Herdr pane and owned Codex stdio launch. Record the exact thread ID
  source before the first prompt, approval, refusal, interruption, exit
  and picker result. The earlier stock-TUI check failed at the same-PID
  switch. Keep it as a [regression reference](design.md#stage-2-live-identity-trial).
- [ ] 2.2 Verify the same-logon local boundary. The raw Herdr pipe answered
  an earlier read across two logons of the same account. Verify refusal
  of live endpoints from a different logon and from a different user,
  plus a stale generation, reused ID, adjacent pane and relogon. Test the
  common disconnect checks, positive ownership capability and the Windows
  manual Worker's deferral before reserve. Exercise missing capabilities and supported peer versions without
  unsafe fallback. Preserve eligible native Delivery on macOS and Linux.
- [ ] 2.3 Enroll from an empty standard-user profile. Use another terminal
  for the coordinator. Seat the owned conversation with the picker, create
  one Task, list it and write a Result from that seat, then read and close it
  from the coordinator. Verify zero input permits and Receipts. Follow
  the [installed Windows walkthrough](../../../docs/architecture/agent-and-shell-integration.md#try-the-installed-windows-worker)
  and match the
  [common acceptance checks](../archive/2026-12-27-own-member-sessions/tasks.md).
  Starting from the empty Azami state in 1.3, the enrolled Windows Worker
  used Herdr 0.9.5 and a scripted Codex App Server with the real stdio tools.
  A separate Linux coordinator used the picker to seat the owned pane,
  created one Task, read its Result and closed it. The Windows conversation
  listed the assigned Task and wrote the Result. There were zero native
  input permits, Delivery Receipts or model connections. This run isolated
  Azami state inside an existing unelevated Windows logon. A fresh Windows
  user profile remains unverified.

## 3. Publish the manual workflow through WinGet

Hold Windows WinGet publication until stage 2 passes and the installable
build completes the manual Member workflow.

- [ ] 3.1 Build, optionally sign, and attest the final Windows ZIP in the
  authorized platform-check candidate job. Before either tag, record the
  source SHA, workflow run, final digest, provenance, and Authenticode
  decision. Verify local-manifest install and upgrade under a standard account
  using the retained ZIP. Record the installed owned Codex walkthrough and
  the linked v0.0.3 Member gates in the candidate evidence.
- [ ] 3.2 Bind the approved run and digest to the annotated tag. Verify the
  tag workflow rejects a mismatched run, commit, version, ZIP or attestation
  before upload and publishes the retained Windows ZIP unchanged. Document
  Windows verification against the signer and tagged commit. Verify the
  existing macOS and Linux verification against the tag ref.
- [ ] 3.3 Exercise restart, the manual workflow and uninstall on an
  installed Windows build. Submit the WinGet manifest for the verified
  stable ZIP after publication. Verify macOS Homebrew and Linux mise from
  the same release, retain Linuxbrew tap behavior, and test that WinGet
  catalog delay or rejection leaves both channels available.

## Consolidated acceptance

- [ ] Qualify automatic Task pickup on a standard-user Windows ordinary terminal via the supported Codex route. Verify one input and one correlated start Receipt, manual approval, Message and Report round trip, and continuity after Worker and agent restart.
