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
- [x] 1.3a In an existing standard-user Windows 11 x64 logon with empty Azami state, approve registration over private-CA HTTPS, resume after interruption, and start the foreground Worker twice under the same Node. The follow-up confirmed the saved Credential Manager entry and distinct connection generations.
- [ ] 1.3b Verify a fresh standard-user login, continuity after sign-out and sign-in, interrupted local credential writes, and registration against a disposable Server with publicly trusted HTTPS.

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
- [x] 2.3a Complete the manual Task/Result round trip from empty Azami state in an existing unelevated Windows logon using a scripted Codex App Server. A separate Linux coordinator seated the pane and closed the Task. The run observed no native input permits, Delivery Receipts, or model connections. See the [Windows acceptance record](../../../docs/reviews/windows-manual-workflow-acceptance.md).
- [ ] 2.3b Repeat the [installed Windows walkthrough](../../../docs/architecture/agent-and-shell-integration.md#try-the-installed-windows-worker) in a fresh standard-user profile with live Codex and a separate coordinator. Verify Task pickup, Result and closure with zero input permits and Receipts.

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
- [ ] 3.3 Exercise restart, the manual workflow and uninstall on an installed Windows candidate. Use the same candidate for macOS Homebrew and Linux mise and retain Linuxbrew tap behavior.

## Consolidated acceptance

- [ ] Qualify automatic Task pickup on a standard-user Windows ordinary terminal via the supported Codex route. Verify one input and one correlated start Receipt, manual approval, Message and Report round trip, and continuity after Worker and agent restart.

## After v0.0.3: Published channel verification

- [ ] Submit the WinGet manifest for the verified stable ZIP and verify the published channel. Verify the official Homebrew tap and public mise archives. A WinGet catalog delay or rejection leaves Homebrew and mise available.
