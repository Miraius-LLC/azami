# Tasks

## 1. Enroll and restart the foreground Worker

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

## Next release: Windows Codex outside Herdr

- [ ] Qualify automatic Task pickup on a standard-user Windows ordinary terminal via the supported Codex route. Verify one input and one correlated start Receipt, manual approval, Message and Report round trip, and continuity after Worker and agent restart.

## After v0.0.3: Published channel verification

- [ ] Submit the WinGet manifest for the verified stable ZIP and verify the published channel. Verify the official Homebrew tap and public mise archives. A WinGet catalog delay or rejection leaves Homebrew and mise available.

## Windows login startup

- [ ] Qualify the limited interactive login task on the installed Windows candidate. Verify one task and one console-free Worker after repeat install and sign-in, saved enrollment and trust, separate registration/process/connection status, bounded cooperative restart and uninstall, and preservation of unowned tasks and configuration. Reuse the same standard-user session for the installed walkthrough.
